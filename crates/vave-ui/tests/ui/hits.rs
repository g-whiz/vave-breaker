use vave_ui::{Button, Knob, Screen};

use crate::stage::{Stage, black, button, white};

fn drums() -> Stage {
    let mut stage = Stage::new();
    stage.open(0, 0);
    assert_eq!(stage.interface.screen(), Screen::Steps);
    stage
}

#[test]
fn a_white_key_sets_a_step_and_removes_it_again() {
    let mut stage = drums();
    stage.press(white(4));
    assert_eq!(stage.notes(0, 0), [(4, 16, 0, 100)]);
    stage.wait(100);
    stage.release(white(4));
    assert_eq!(stage.notes(0, 0), [(4, 16, 0, 100)]);
    stage.press(white(4));
    assert_eq!(
        stage.notes(0, 0).len(),
        1,
        "only the release removes a step"
    );
    stage.wait(100);
    stage.release(white(4));
    assert_eq!(stage.notes(0, 0), []);
}

#[test]
fn a_long_press_keeps_an_existing_step() {
    let mut stage = drums();
    stage.tap(white(4));
    stage.press(white(4));
    stage.wait(1_000);
    stage.release(white(4));
    assert_eq!(stage.notes(0, 0).len(), 1);
}

#[test]
fn select_chooses_the_hit_and_black_keys_do_nothing() {
    let mut stage = drums();
    stage.turn(Knob::Select, 2);
    stage.tap(white(0));
    stage.turn(Knob::Select, 100);
    stage.tap(white(1));
    stage.tap(black(3));
    assert_eq!(stage.notes(0, 0), [(0, 16, 2, 100), (1, 16, 7, 100)]);
    assert_eq!(stage.interface.screen(), Screen::Steps);
}

#[test]
fn the_octave_buttons_move_the_view_by_16_steps() {
    let mut stage = drums();
    let (up, down) = (button(Button::OctaveUp), button(Button::OctaveDown));
    stage.tap(up);
    stage.tap(white(3));
    for _ in 0..5 {
        stage.tap(up);
    }
    stage.tap(white(15));
    let steps = |stage: &Stage| {
        let view = stage.session.song().clip(crate::stage::clip(0, 0));
        view.settings().steps().number()
    };
    assert_eq!(steps(&stage), 64);
    stage.tap(white(15));
    assert_eq!(steps(&stage), 32, "the clip is as long as its notes need");
    for _ in 0..5 {
        stage.tap(down);
    }
    stage.tap(white(0));
    assert_eq!(stage.notes(0, 0), [(0, 16, 0, 100), (19, 16, 0, 100)]);
}

#[test]
fn knobs_change_only_the_held_steps_and_keep_them() {
    let mut stage = drums();
    stage.tap(white(0));
    stage.tap(white(1));
    stage.turn(Knob::One, 1);
    stage.press(white(1));
    stage.turn(Knob::One, -5);
    stage.turn(Knob::Two, 4);
    stage.turn(Knob::Three, -2);
    stage.turn(Knob::Four, -3);
    stage.turn(Knob::Select, 3);
    stage.wait(50);
    stage.release(white(1));
    let notes = stage.raw_notes(0, 0);
    let [first, second] = notes.as_slice() else {
        panic!("both notes stay");
    };
    assert_eq!((first.level().number(), first.pan().number()), (100, 0));
    assert_eq!((second.level().number(), second.pan().number()), (80, 16));
    assert_eq!(second.engine_value().number(), -8);
    assert_eq!(second.chance().number(), 85);
}

#[test]
fn presets_shows_the_other_values_of_a_held_step() {
    let mut stage = drums();
    stage.press(white(2));
    stage.turn(Knob::Presets, 1);
    stage.turn(Knob::One, 3);
    stage.turn(Knob::Two, 2);
    stage.turn(Knob::Three, 1);
    stage.turn(Knob::Four, -4);
    let [note] = stage.raw_notes(0, 0)[..] else {
        panic!("one note");
    };
    assert_eq!((note.micro_timing(), note.repeats().count()), (12, 3));
    assert_eq!(note.condition(), vave_seq::Condition::Fill);
    assert_eq!(note.fine_offset().number(), -20);
}

#[test]
fn values_stop_at_their_ends() {
    let mut stage = drums();
    stage.press(white(2));
    for page in [-1, 1] {
        stage.turn(Knob::Presets, page);
        for detents in [i8::MIN, i8::MAX, i8::MAX, i8::MIN, i8::MIN] {
            for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
                stage.turn(knob, detents);
            }
        }
    }
    let [note] = stage.raw_notes(0, 0)[..] else {
        panic!("one note");
    };
    assert_eq!((note.level().number(), note.chance().number()), (4, 1));
    assert_eq!((note.pan().number(), note.micro_timing()), (-64, -64));
}

#[test]
fn a_full_song_refuses_steps_and_stays_whole() {
    let mut stage = drums();
    let mut refused = 0;
    for hit in 0..8 {
        for page in 0..4 {
            for key in 0..16 {
                stage.tap(white(key));
                refused += u32::from(stage.interface.take_refusal().is_some());
            }
            if page < 3 {
                stage.tap(button(Button::OctaveUp));
            }
        }
        for _ in 0..3 {
            stage.tap(button(Button::OctaveDown));
        }
        stage.turn(Knob::Select, 1);
        assert_eq!(hit >= 2, refused > 0, "two hits fill a clip");
    }
    assert_eq!(stage.notes(0, 0).len() + refused as usize, 8 * 64);
    stage.draw();
}
