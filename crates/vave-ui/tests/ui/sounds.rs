//! Which notes sound, and that none of them hangs.

use vave_seq::{Command, Condition};
use vave_ui::{Button, Control, Knob};

use crate::stage::{Stage, black, button, white};

const LOWEST: u8 = 29;

fn stage_on_track(number: i8) -> Stage {
    let mut stage = Stage::new();
    stage.turn(Knob::Select, number);
    stage.tap(button(Button::Edit));
    stage
}

#[test]
fn the_keys_of_each_track_play_its_sounds_until_they_go_up() {
    let cases: [(i8, Control, (u8, u8)); 5] = [
        (0, white(5), (0, 5)),
        (1, white(15), (1, 15)),
        (2, white(0), (2, LOWEST)),
        (2, black(0), (2, LOWEST + 1)),
        (3, white(0), (3, LOWEST + 24)),
    ];
    for (on, key, sound) in cases {
        let mut stage = stage_on_track(on);
        stage.press(key);
        stage.play(100);
        assert_eq!(stage.sounding(), [sound]);
        stage.release(key);
        stage.play(100);
        assert_eq!(
            (stage.starts.clone(), stage.sounding()),
            (vec![sound], vec![])
        );
    }
    let mut stage = stage_on_track(0);
    stage.tap(white(8));
    stage.tap(black(4));
    assert_eq!(stage.starts_within(100), [], "a kit has eight sounds");
}

#[test]
fn a_key_that_plays_a_sound_also_selects_it() {
    let mut stage = stage_on_track(0);
    stage.tap(white(5));
    stage.tap(button(Button::Seq));
    stage.tap(white(0));
    assert_eq!(stage.notes(0, 0), [(0, 16, 5, 100)]);
}

#[test]
fn an_entered_step_sounds_only_while_the_song_is_stopped() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.turn(Knob::Select, 3);
    stage.press(white(0));
    assert_eq!(stage.starts_within(50), [(0, 3)]);
    stage.release(white(0));
    stage.play(50);
    assert_eq!(stage.sounding(), []);
    stage.tap(button(Button::Play));
    assert_eq!(stage.starts_within(50), [(0, 3)], "the clip plays its note");
    stage.tap(white(8));
    assert_eq!(stage.starts_within(50), []);
}

#[test]
fn an_entered_note_of_a_melody_sounds_until_its_key_goes_up() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(0));
    stage.play(500);
    assert_eq!(stage.sounding(), [(2, LOWEST)]);
    stage.tap(button(Button::Home));
    stage.play(50);
    assert_eq!(stage.sounding(), [(2, LOWEST)]);
    stage.release(white(0));
    stage.play(50);
    assert_eq!(stage.sounding(), []);
}

#[test]
fn a_fill_lasts_as_long_as_its_key_is_down() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.press(white(0));
    stage.turn(Knob::Presets, 1);
    stage.turn(Knob::Three, 1);
    stage.release(white(0));
    assert_eq!(stage.raw_notes(0, 0)[0].condition(), Condition::Fill);
    stage.tap(button(Button::Home));
    stage.play(50);
    let bars = 4_100;
    stage.tap(white(0));
    assert_eq!(stage.starts_within(bars).len(), 0);
    stage.press(black(10));
    assert_ne!(stage.starts_within(bars).len(), 0);
    stage.release(black(10));
    assert_eq!(stage.starts_within(bars).len(), 0);
}

#[test]
fn every_note_ends_after_all_keys_are_up() {
    let mut random = 0x9e37_79b9_u32;
    let mut below = |end: u32| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 8) % end
    };
    let buttons = [
        Button::OctaveDown,
        Button::OctaveUp,
        Button::Edit,
        Button::Home,
        Button::Seq,
        Button::Play,
    ];
    let keys = (0..16).map(white).chain((0..11).map(black));
    let controls: Vec<Control> = keys.chain(buttons.map(button)).collect();
    let knobs = [Knob::Select, Knob::Presets, Knob::Algorithm, Knob::One];
    for round in 0..60 {
        let mut stage = Stage::with_demo();
        let mut down: Vec<Control> = Vec::new();
        for _ in 0..200 {
            match below(8) {
                0..4 => {
                    let control = controls[below(33) as usize];
                    if !down.contains(&control) {
                        down.push(control);
                        stage.press(control);
                    }
                }
                4..6 if !down.is_empty() => {
                    let count = u32::try_from(down.len()).unwrap();
                    stage.release(down.swap_remove(below(count) as usize));
                }
                6 => {
                    let detents = i8::try_from(below(9)).unwrap() - 4;
                    stage.turn(knobs[below(4) as usize], detents);
                }
                _ => stage.play(below(400)),
            }
        }
        for control in down {
            stage.release(control);
        }
        stage.session.command(Command::Stop);
        stage.play(300);
        assert_ne!(stage.starts, [], "round {round}");
        assert_eq!(stage.sounding(), [], "round {round}");
    }
}

#[test]
fn a_full_inbox_ends_every_note_of_the_track() {
    let mut stage = stage_on_track(2);
    stage.press(white(0));
    stage.play(20);
    assert_eq!(stage.sounding(), [(2, LOWEST)]);
    for _ in 0..16 {
        stage.tap(white(1));
    }
    stage.press(white(2));
    stage.play(20);
    assert_eq!(stage.sounding(), [], "32 messages fill the inbox");
}
