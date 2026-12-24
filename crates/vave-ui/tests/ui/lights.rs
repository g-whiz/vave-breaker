//! Which controls are lit on each screen.

use vave_ui::{Button, Knob};

use crate::stage::{Stage, black, button, white};

fn octave_lights(stage: &Stage) -> (bool, bool) {
    let lit = |name| stage.is_lit(button(name));
    (lit(Button::OctaveDown), lit(Button::OctaveUp))
}

#[test]
fn the_overview_lights_what_plays_and_its_own_screen_key() {
    let mut stage = Stage::with_demo();
    assert_eq!(stage.lit_keys(), (vec![], vec![0]));
    assert!(!stage.is_lit(button(Button::Play)));
    stage.tap(black(6));
    stage.play(50);
    assert_eq!(stage.lit_keys(), (vec![0, 4, 8, 12], vec![0, 6]));
    assert!(stage.is_lit(button(Button::Play)));
    stage.press(black(10));
    assert_eq!(stage.lit_keys().1, [0, 6, 10]);
    stage.release(black(10));
    assert_eq!(octave_lights(&stage), (false, false));
}

#[test]
fn a_waiting_scene_blinks_with_its_clips() {
    let mut stage = Stage::with_demo();
    stage.tap(black(6));
    stage.play(50);
    stage.tap(black(7));
    let mut seen = Vec::new();
    for _ in 0..8 {
        seen.push((stage.is_lit(black(7)), stage.is_lit(white(1))));
        stage.wait(125);
    }
    assert!(seen.contains(&(true, true)) && seen.contains(&(false, false)));
    assert!(seen.iter().all(|(scene, clip)| scene == clip));
}

#[test]
fn the_mixer_lights_mutes_solos_and_throws() {
    let mut stage = Stage::with_demo();
    stage.tap(black(1));
    assert_eq!(stage.lit_keys(), (vec![], vec![1]));
    stage.tap(white(0));
    stage.tap(white(5));
    stage.press(white(10));
    stage.press(white(15));
    assert_eq!(stage.lit_keys().0, [0, 5, 10, 15]);
    stage.release(white(10));
    stage.release(white(15));
    assert_eq!(stage.lit_keys().0, [0, 5]);
}

#[test]
fn a_step_editor_lights_the_steps_of_the_selected_sound() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    assert_eq!(octave_lights(&stage), (false, true));
    stage.tap(white(4));
    stage.turn(Knob::Select, 1);
    stage.tap(white(6));
    assert_eq!(stage.lit_keys(), (vec![6], vec![]));
    stage.turn(Knob::Select, -1);
    assert_eq!(stage.lit_keys(), (vec![4], vec![]));
    stage.tap(button(Button::OctaveUp));
    assert_eq!(stage.lit_keys(), (vec![], vec![]));
    assert_eq!(octave_lights(&stage), (true, true));
    for _ in 0..2 {
        stage.tap(button(Button::OctaveUp));
    }
    assert_eq!(octave_lights(&stage), (true, false));
}

#[test]
fn the_step_that_plays_inverts_its_light() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.tap(white(0));
    stage.tap(button(Button::Play));
    stage.play(10);
    assert_eq!(stage.lit_keys().0, []);
    stage.play(140);
    assert_eq!(stage.lit_keys().0, [0, 1]);
}

#[test]
fn a_melody_lights_the_notes_at_the_selected_step_and_its_octave() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    assert_eq!(octave_lights(&stage), (true, false), "a bass starts lower");
    stage.press(white(0));
    stage.press(black(3));
    stage.turn(Knob::Select, 1);
    stage.release(white(0));
    stage.release(black(3));
    assert_eq!(stage.lit_keys(), (vec![0], vec![3]));
    stage.turn(Knob::Select, 1);
    assert_eq!(stage.lit_keys(), (vec![], vec![]));
    for _ in 0..2 {
        stage.tap(button(Button::OctaveUp));
    }
    assert_eq!(octave_lights(&stage), (false, false));
    stage.tap(button(Button::OctaveUp));
    assert_eq!(octave_lights(&stage), (false, true));
}

#[test]
fn a_track_lights_the_keys_that_are_down() {
    let mut stage = Stage::new();
    stage.turn(Knob::Select, 2);
    stage.tap(button(Button::Edit));
    stage.press(white(3));
    stage.press(black(7));
    assert_eq!(stage.lit_keys(), (vec![3], vec![7]));
    stage.release(white(3));
    assert_eq!(stage.lit_keys(), (vec![], vec![7]));
}
