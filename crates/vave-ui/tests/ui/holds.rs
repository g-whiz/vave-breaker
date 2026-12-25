//! What a held key does when the screen, the clip, or a knob changes meanwhile.

use vave_seq::{ClipSettings, Edit, StepCount};
use vave_ui::{Button, Control, Knob, Screen};

use crate::stage::{Stage, black, button, track, white};

const LOWEST: u8 = 29;

#[test]
fn a_key_held_across_a_change_of_the_clip_changes_no_note() {
    let mut stage = Stage::with_demo();
    stage.open(2, 0);
    let bass = stage.notes(2, 0);
    let pads = stage.notes(3, 0);
    stage.press(white(0));
    stage.tap(button(Button::Home));
    stage.open(3, 0);
    stage.turn(Knob::One, -5);
    stage.turn(Knob::Select, 3);
    assert_eq!(stage.notes(2, 0), bass);
    assert_eq!(stage.notes(3, 0), pads);
    stage.release(white(0));
    stage.wait(1_000);
    assert_eq!(stage.notes(2, 0), bass);
}

#[test]
fn a_key_held_while_the_editor_opens_again_changes_no_note() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.turn(Knob::Select, 5);
    stage.press(white(0));
    stage.turn(Knob::Select, 1);
    assert_eq!(stage.notes(2, 0), [(5, 32, LOWEST, 100)]);
    stage.tap(button(Button::Seq));
    stage.tap(button(Button::Seq));
    assert_eq!(stage.interface.screen(), Screen::Steps);
    stage.turn(Knob::Select, 1);
    assert_eq!(stage.notes(2, 0), [(5, 32, LOWEST, 100)]);
    stage.play(20);
    assert_eq!(stage.sounding(), [(2, LOWEST)], "the key still sounds");
    stage.release(white(0));
    stage.play(20);
    assert_eq!(stage.sounding(), []);
}

#[test]
fn a_longer_note_takes_the_place_of_those_it_covers_when_the_editor_opens_again() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.turn(Knob::Select, 3);
    stage.tap(white(0));
    stage.turn(Knob::Select, -3);
    stage.press(white(0));
    stage.turn(Knob::Select, 5);
    stage.tap(button(Button::Seq));
    stage.tap(button(Button::Seq));
    stage.release(white(0));
    assert_eq!(stage.notes(2, 0), [(0, 96, LOWEST, 100)]);
}

#[test]
fn a_held_note_changes_again_after_a_look_at_another_screen() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(0));
    let home = button(Button::Home);
    stage.press(home);
    stage.press(black(1));
    stage.release(home);
    stage.turn(Knob::One, -5);
    assert_eq!(stage.notes(2, 0), [(0, 16, LOWEST, 100)], "the mixer shows");
    stage.wait(400);
    stage.release(black(1));
    stage.turn(Knob::One, -5);
    assert_eq!(stage.notes(2, 0), [(0, 16, LOWEST, 80)]);
}

#[test]
fn a_turn_of_any_knob_keeps_a_held_note() {
    let knobs = [
        Knob::Select,
        Knob::Presets,
        Knob::Algorithm,
        Knob::One,
        Knob::Two,
        Knob::Three,
        Knob::Four,
    ];
    for (on, knob) in [0, 1, 2]
        .into_iter()
        .flat_map(|on| knobs.map(|knob| (on, knob)))
    {
        let mut stage = Stage::new();
        stage.open(on, 0);
        stage.tap(white(0));
        stage.press(white(0));
        stage.turn(knob, 1);
        stage.release(white(0));
        stage.wait(1_000);
        assert_eq!(stage.notes(on, 0).len(), 1, "track {on}, {knob:?}");
    }
}

#[test]
fn a_second_tap_with_a_turn_does_not_split() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(0));
    stage.turn(Knob::Select, 3);
    stage.release(white(0));
    stage.turn(Knob::Select, -1);
    stage.tap(white(0));
    stage.press(white(0));
    stage.turn(Knob::Presets, 1);
    stage.release(white(0));
    stage.wait(1_000);
    assert_eq!(stage.notes(2, 0), [(0, 64, LOWEST, 100)]);
}

#[test]
fn two_keys_of_one_note_after_a_change_of_the_octave_hold_it_once() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(7));
    stage.tap(button(Button::OctaveUp));
    stage.press(white(0));
    stage.turn(Knob::One, -5);
    assert_eq!(stage.notes(2, 0), [(0, 16, LOWEST + 12, 80)]);
    stage.release(white(0));
    assert_eq!(stage.notes(2, 0).len(), 1);
    stage.turn(Knob::Select, 1);
    assert_eq!(stage.notes(2, 0), [(0, 32, LOWEST + 12, 80)]);
}

#[test]
fn the_editor_opens_the_clip_that_a_scene_launched() {
    let mut stage = Stage::with_demo();
    stage.tap(black(7));
    stage.play(50);
    stage.tap(button(Button::Edit));
    stage.tap(button(Button::Seq));
    let before = (stage.notes(0, 0), stage.notes(0, 1));
    stage.tap(button(Button::OctaveUp));
    stage.tap(white(15));
    assert_eq!(stage.notes(0, 0), before.0);
    assert_eq!(stage.notes(0, 1).len(), before.1.len() + 1);
}

#[test]
fn a_clip_launched_while_the_overview_is_held_stays_selected() {
    let mut stage = Stage::with_demo();
    stage.tap(black(1));
    stage.press(black(0));
    stage.wait(400);
    stage.tap(white(1));
    stage.wait(400);
    stage.release(black(0));
    assert_eq!(stage.interface.screen(), Screen::Mixer);
    stage.tap(black(0));
    stage.tap(button(Button::Seq));
    let before = stage.notes(0, 1).len();
    stage.tap(button(Button::OctaveUp));
    stage.tap(white(15));
    assert_eq!(stage.notes(0, 1).len(), before + 1);
}

#[test]
fn an_editor_stays_on_its_clip_after_a_look_at_the_overview() {
    let mut stage = Stage::with_demo();
    stage.open(0, 0);
    let home = button(Button::Home);
    stage.press(home);
    stage.press(black(0));
    stage.release(home);
    stage.tap(white(1));
    stage.turn(Knob::Select, 2);
    stage.wait(400);
    stage.release(black(0));
    assert_eq!(stage.interface.screen(), Screen::Steps);
    let before = stage.notes(0, 0).len();
    stage.tap(button(Button::OctaveUp));
    stage.tap(white(15));
    assert_eq!(stage.notes(0, 0).len(), before + 1);
}

#[test]
fn edit_ignores_a_clip_key_that_was_pressed_on_another_screen() {
    let mut stage = Stage::with_demo();
    stage.press(white(4));
    stage.tap(black(1));
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert!(stage.session.is_running());
}

#[test]
fn edit_with_a_held_sound_stays_on_the_track() {
    let mut stage = Stage::new();
    stage.tap(button(Button::Edit));
    stage.press(white(2));
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Track);
    let status = stage.session.status(&stage.patches);
    assert_eq!(status.track(track(0)).clip(), None);
}

#[test]
fn a_longer_clip_keeps_its_length_until_its_last_note_leaves() {
    let steps = |stage: &Stage, place: u8| {
        let clip = stage.session.song().clip(crate::stage::clip(0, place));
        clip.settings().steps().number()
    };
    let mut stage = Stage::new();
    stage.open(0, 0);
    let place = crate::stage::clip(0, 0);
    let old = stage.session.song().clip(place).settings();
    let long = ClipSettings::new(StepCount::new(48).unwrap(), old.step_length(), old.swing());
    stage.session.edit(&Edit::Settings(place, long)).unwrap();
    stage.tap(white(0));
    stage.tap(white(1));
    stage.tap(white(1));
    assert_eq!(steps(&stage, 0), 48);
    for _ in 0..3 {
        stage.tap(button(Button::OctaveUp));
    }
    stage.tap(white(0));
    assert_eq!(steps(&stage, 0), 64);
    stage.tap(white(0));
    assert_eq!(steps(&stage, 0), 16);
}

#[test]
fn an_editor_opens_at_its_first_step_with_the_first_values() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.turn(Knob::Select, 20);
    stage.press(white(0));
    stage.turn(Knob::Presets, 1);
    stage.release(white(0));
    stage.tap(button(Button::Home));
    stage.open(2, 0);
    stage.press(white(1));
    stage.turn(Knob::One, -5);
    let notes = stage.notes(2, 0);
    assert_eq!(notes, [(0, 16, LOWEST + 2, 80), (20, 16, LOWEST, 100)]);
}

#[test]
fn several_looks_return_to_the_first_screen() {
    let mut stage = Stage::new();
    stage.tap(black(1));
    stage.press(black(2));
    stage.press(black(3));
    stage.release(black(2));
    stage.wait(400);
    assert_eq!(stage.interface.screen(), Screen::Macros);
    stage.release(black(3));
    assert_eq!(stage.interface.screen(), Screen::Mixer);
}

#[test]
fn a_screen_that_opens_during_a_look_stays() {
    let mut stage = Stage::new();
    stage.press(black(1));
    stage.tap(button(Button::Seq));
    stage.wait(400);
    stage.release(black(1));
    assert_eq!(stage.interface.screen(), Screen::Steps);
}

#[test]
fn edit_does_not_leave_a_screen_while_home_is_down() {
    let mut stage = Stage::new();
    stage.tap(button(Button::Edit));
    stage.chord(button(Button::Home), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Track);
}

#[test]
fn a_look_ends_the_wait_for_a_second_tap() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(0));
    stage.turn(Knob::Select, 3);
    stage.release(white(0));
    stage.tap(white(0));
    assert_eq!(stage.notes(2, 0).len(), 1);
    stage.press(button(Button::Home));
    stage.press(black(1));
    assert_eq!(stage.notes(2, 0), []);
}

/// The name of something that a user does meanwhile, and how.
type Way = (&'static str, fn(&mut Stage));

/// Presses the key of a note, does something else, and releases the key soon.
fn is_kept(on: u8, meanwhile: fn(&mut Stage)) -> bool {
    let mut stage = Stage::new();
    stage.open(on, 0);
    stage.tap(white(0));
    stage.press(white(0));
    meanwhile(&mut stage);
    stage.release(white(0));
    stage.wait(1_000);
    stage.notes(on, 0).len() == 1
}

#[test]
fn a_short_press_removes_no_note_that_no_longer_shows() {
    for on in [0, 1, 2] {
        assert!(!is_kept(on, |_| {}), "a tap removes a note of track {on}");
        let ways: [Way; 5] = [
            ("HOME", |stage| stage.tap(button(Button::Home))),
            ("SEQ", |stage| stage.tap(button(Button::Seq))),
            ("OCT+", |stage| stage.tap(button(Button::OctaveUp))),
            ("OCT-", |stage| stage.tap(button(Button::OctaveDown))),
            ("a look at the mixer", |stage| {
                stage.press(button(Button::Home));
                stage.press(black(1));
            }),
        ];
        for (name, way) in ways {
            assert!(is_kept(on, way), "track {on}, {name}");
        }
    }
}

#[test]
fn a_knob_changes_no_step_on_another_page() {
    for on in [0, 1] {
        let mut stage = Stage::new();
        stage.open(on, 0);
        stage.press(white(0));
        stage.tap(button(Button::OctaveDown));
        stage.turn(Knob::One, -5);
        let changed = [(0, 16, 0, 80)];
        assert_eq!(stage.notes(on, 0), changed, "the first page still shows");
        stage.tap(button(Button::OctaveUp));
        stage.turn(Knob::One, -5);
        stage.tap(button(Button::OctaveDown));
        stage.turn(Knob::One, -5);
        assert_eq!(stage.notes(on, 0), changed);
        stage.release(white(0));
        assert_eq!(stage.notes(on, 0), changed);
    }
}

#[test]
fn a_knob_scrolls_a_melody_back_to_the_held_note() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    let roll = |stage: &Stage| stage.drawn_from(0)[40 * 240..200 * 240].to_vec();
    stage.press(white(4));
    stage.turn(Knob::Algorithm, 60);
    let away = roll(&stage);
    stage.wait(100);
    assert!(roll(&stage) == away, "nothing scrolls on its own");
    stage.turn(Knob::One, -5);
    assert!(roll(&stage) != away, "the knob shows the note again");
}

const BUTTONS: [Button; 14] = [
    Button::OctaveDown,
    Button::OctaveUp,
    Button::Fx,
    Button::Sel,
    Button::Env,
    Button::Lfo,
    Button::Edit,
    Button::Glo,
    Button::Home,
    Button::Save,
    Button::Arp,
    Button::Seq,
    Button::Play,
    Button::Rec,
];

#[test]
fn a_button_keeps_a_held_note_whichever_goes_up_first() {
    for on in [0, 1, 2] {
        for name in BUTTONS {
            for is_key_first in [true, false] {
                let mut stage = Stage::new();
                stage.open(on, 0);
                stage.tap(white(0));
                stage.wait(1_000);
                stage.press(white(0));
                stage.press(button(name));
                stage.wait(50);
                let mut order = [white(0), button(name)];
                if !is_key_first {
                    order.reverse();
                }
                for control in order {
                    stage.release(control);
                }
                stage.wait(1_000);
                let count = stage.notes(on, 0).len();
                assert_eq!(count, 1, "track {on}, {name:?}, key first: {is_key_first}");
            }
        }
    }
}

#[test]
fn home_and_a_screen_key_after_a_short_press_keep_the_note() {
    for on in [0, 1, 2] {
        let mut stage = Stage::new();
        stage.open(on, 0);
        stage.tap(white(0));
        stage.wait(1_000);
        stage.press(white(0));
        stage.press(button(Button::Home));
        stage.release(white(0));
        stage.press(black(1));
        stage.release(black(1));
        stage.release(button(Button::Home));
        stage.wait(1_000);
        assert_eq!(stage.notes(on, 0).len(), 1, "track {on}");
    }
}

/// Taps a set step or note with another key pressed meanwhile, in both orders of release,
/// and returns whether the first note is still there.
fn is_kept_with(on: u8, other: Control) -> [bool; 2] {
    [true, false].map(|is_first| {
        let mut stage = Stage::new();
        stage.open(on, 0);
        stage.tap(white(0));
        stage.wait(1_000);
        let before = stage.notes(on, 0);
        stage.press(white(0));
        stage.press(other);
        let mut order = [white(0), other];
        if !is_first {
            order.reverse();
        }
        for control in order {
            stage.release(control);
        }
        stage.wait(1_000);
        stage.notes(on, 0).contains(&before[0])
    })
}

#[test]
fn a_black_key_keeps_a_held_step_and_is_a_note_of_its_own_in_a_melody() {
    for number in 0..11 {
        for on in [0, 1] {
            assert_eq!(is_kept_with(on, black(number)), [true; 2], "{on}, {number}");
        }
    }
    assert_eq!(is_kept_with(2, black(0)), [false; 2]);
}

#[test]
fn a_short_press_of_two_notes_of_a_melody_removes_both() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    let keys = [white(0), black(0)];
    for key in keys {
        stage.press(key);
    }
    for key in keys {
        stage.release(key);
    }
    stage.wait(1_000);
    assert_eq!(stage.notes(2, 0).len(), 2);
    for key in keys {
        stage.press(key);
    }
    for key in keys {
        stage.release(key);
    }
    stage.wait(1_000);
    assert_eq!(stage.notes(2, 0), []);
}
