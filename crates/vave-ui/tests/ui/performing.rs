use vave_seq::ClipIndex;
use vave_ui::{Button, Control, Knob, MixerRow, Screen, Send};

use crate::stage::{Stage, black, button, track, white};

fn clips(stage: &Stage) -> [Option<u8>; 4] {
    [0, 1, 2, 3].map(|on| {
        let status = stage.session.status(&stage.patches).track(track(on));
        status.position().and(status.clip()).map(ClipIndex::number)
    })
}

#[test]
fn a_clip_key_starts_a_stopped_unit() {
    let mut stage = Stage::with_demo();
    stage.tap(white(8));
    stage.play(10);
    assert!(stage.session.is_running());
    assert_eq!(clips(&stage), [None, None, Some(0), None]);
    stage.tap(button(Button::Play));
    stage.play(10);
    assert_eq!(clips(&stage), [None; 4]);
}

#[test]
fn a_launch_waits_and_blinks_until_the_next_bar() {
    let mut stage = Stage::with_demo();
    stage.tap(white(0));
    stage.play(100);
    stage.tap(white(1));
    let is_lit = |stage: &Stage| {
        let lights = stage.interface.lights(&stage.session, stage.time());
        lights.is_on(white(1))
    };
    let before = is_lit(&stage);
    stage.wait(250);
    assert_ne!(is_lit(&stage), before);
    stage.play(1_000);
    assert_eq!(clips(&stage)[0], Some(0));
    stage.play(500);
    assert_eq!(clips(&stage)[0], Some(1));
    for _ in 0..4 {
        assert!(is_lit(&stage));
        stage.wait(125);
    }
}

#[test]
fn edit_opens_a_held_clip_and_takes_its_launch_back() {
    let mut stage = Stage::with_demo();
    stage.tap(white(0));
    stage.play(100);
    stage.tap(white(2));
    stage.chord(white(1), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Steps);
    stage.play(2_000);
    assert_eq!(clips(&stage)[0], Some(2), "the earlier launch still counts");
}

#[test]
fn edit_stops_a_unit_that_the_held_clip_started() {
    let mut stage = Stage::with_demo();
    stage.press(white(4));
    stage.play(50);
    assert!(stage.session.is_running());
    stage.tap(button(Button::Edit));
    stage.play(50);
    assert!(!stage.session.is_running());
}

#[test]
fn an_empty_clip_opens_and_its_key_alone_does_nothing() {
    let mut stage = Stage::new();
    stage.tap(white(5));
    assert!(!stage.session.is_running());
    stage.open(1, 1);
    assert_eq!(stage.interface.screen(), Screen::Steps);
}

#[test]
fn edit_and_home_move_between_the_levels() {
    let mut stage = Stage::with_demo();
    let (edit, home, seq) = (
        button(Button::Edit),
        button(Button::Home),
        button(Button::Seq),
    );
    stage.tap(edit);
    assert_eq!(stage.interface.screen(), Screen::Track);
    stage.tap(seq);
    assert_eq!(stage.interface.screen(), Screen::Steps);
    stage.tap(seq);
    assert_eq!(stage.interface.screen(), Screen::Track);
    stage.tap(edit);
    assert_eq!(stage.interface.screen(), Screen::Overview);
    stage.open(3, 0);
    stage.tap(home);
    assert_eq!(stage.interface.screen(), Screen::Overview);
}

#[test]
fn a_tap_on_a_screen_key_switches_and_a_hold_only_shows() {
    let mut stage = Stage::with_demo();
    stage.tap(black(1));
    assert_eq!(stage.interface.screen(), Screen::Mixer);
    stage.press(black(2));
    stage.wait(349);
    stage.release(black(2));
    assert_eq!(stage.interface.screen(), Screen::Effects);
    stage.press(black(0));
    assert_eq!(stage.interface.screen(), Screen::Overview);
    stage.wait(350);
    stage.release(black(0));
    assert_eq!(stage.interface.screen(), Screen::Effects);
}

#[test]
fn home_and_a_screen_key_leave_a_track() {
    let mut stage = Stage::with_demo();
    stage.open(2, 0);
    let before = stage.notes(2, 0);
    let home = button(Button::Home);
    stage.chord(home, black(1));
    assert_eq!(stage.interface.screen(), Screen::Mixer, "HOME was used");
    assert_eq!(stage.notes(2, 0), before);
}

#[test]
fn a_look_from_a_track_returns_to_it() {
    let mut stage = Stage::with_demo();
    stage.open(2, 0);
    stage.press(button(Button::Home));
    stage.press(black(1));
    stage.release(button(Button::Home));
    stage.wait(1_000);
    assert_eq!(stage.interface.screen(), Screen::Mixer);
    stage.release(black(1));
    assert_eq!(stage.interface.screen(), Screen::Steps);
}

#[test]
fn scenes_start_the_clips_that_exist() {
    let mut stage = Stage::new();
    for (on, place) in [(0, 0), (1, 0), (2, 0), (3, 0), (0, 2), (1, 2)] {
        stage.open(on, place);
        stage.tap(white(0));
        stage.tap(button(Button::Home));
    }
    stage.tap(black(6));
    stage.play(10);
    assert_eq!(clips(&stage), [Some(0); 4]);
    stage.tap(black(8));
    stage.play(2_500);
    assert_eq!(clips(&stage), [Some(2), Some(2), Some(0), Some(0)]);
}

#[test]
fn play_without_a_choice_starts_the_first_scene() {
    let mut stage = Stage::with_demo();
    stage.tap(button(Button::Play));
    stage.play(10);
    assert_eq!(clips(&stage), [Some(0); 4]);
}

#[test]
fn the_mixer_changes_the_selected_row() {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Two, -2);
    stage.tap(black(1));
    stage.turn(Knob::Two, 1);
    stage.turn(Knob::Select, 1);
    stage.turn(Knob::Four, -100);
    stage.turn(Knob::Select, 1);
    stage.turn(Knob::One, 3);
    let strip = |on: u8| stage.session.mixer().strip(track(on));
    assert_eq!(strip(1).value(MixerRow::Level), 84);
    assert_eq!(strip(3).value(MixerRow::Pan), -128);
    assert_eq!(strip(0).send(Send::Delay), 12);
}

#[test]
fn mute_and_solo_stay_and_throws_last_while_held() {
    let mut stage = Stage::with_demo();
    stage.tap(black(1));
    let heard = |stage: &Stage| [0, 1, 2, 3].map(|on| stage.session.mixer().is_heard(track(on)));
    stage.tap(white(0));
    assert_eq!(heard(&stage), [false, true, true, true]);
    stage.tap(white(9));
    assert_eq!(heard(&stage), [false, false, true, false]);
    stage.tap(white(9));
    stage.tap(white(0));
    assert_eq!(heard(&stage), [true; 4]);
    stage.press(white(7));
    let reverb = |stage: &Stage| stage.session.mixer().strip(track(1)).send(Send::Reverb);
    assert_eq!(reverb(&stage), 128);
    stage.tap(black(0));
    stage.release(white(7));
    assert_eq!(reverb(&stage), 8, "the release counts on every screen");
}

#[test]
fn no_order_of_events_breaks_the_interface() {
    let mut stage = Stage::with_demo();
    let mut random = 7_u32;
    let mut below = |end: u32| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 8) % end
    };
    let controls: Vec<Control> = (0..16)
        .map(white)
        .chain((0..11).map(black))
        .chain(
            [
                Button::OctaveDown,
                Button::OctaveUp,
                Button::Edit,
                Button::Home,
                Button::Seq,
                Button::Play,
                Button::Save,
            ]
            .map(button),
        )
        .collect();
    let knobs = [
        Knob::Select,
        Knob::Presets,
        Knob::Algorithm,
        Knob::One,
        Knob::Four,
    ];
    for _ in 0..4_000 {
        let control = controls[below(34) as usize];
        match below(8) {
            0..3 => stage.press(control),
            3..6 => stage.release(control),
            6 => {
                let detents = i8::try_from(below(9)).unwrap() - 4;
                stage.turn(knobs[below(5) as usize], detents);
            }
            _ => stage.play(below(400)),
        }
        if below(20) == 0 {
            stage.draw();
        }
    }
}

#[test]
fn edit_changes_nothing_that_plays_after_the_launch_came_true() {
    let mut stage = Stage::with_demo();
    stage.tap(white(0));
    stage.play(100);
    stage.tap(white(2));
    stage.press(white(1));
    stage.play(2_000);
    assert_eq!(clips(&stage)[0], Some(1));
    stage.tap(button(Button::Edit));
    stage.release(white(1));
    stage.play(2_000);
    assert_eq!(clips(&stage)[0], Some(1));
}

#[test]
fn play_in_a_step_editor_starts_its_clip() {
    let mut stage = Stage::with_demo();
    stage.open(0, 3);
    stage.tap(white(0));
    stage.tap(button(Button::Play));
    stage.play(10);
    assert_eq!(clips(&stage), [Some(3), None, None, None]);
}

#[test]
fn play_starts_the_clips_that_wait() {
    let mut stage = Stage::with_demo();
    stage.tap(black(7));
    stage.tap(button(Button::Play));
    assert!(!stage.session.is_running());
    stage.tap(button(Button::Play));
    stage.play(10);
    assert_eq!(clips(&stage), [Some(1); 4]);
}

/// Four bars at 165 BPM, the length of the longest clip of the demo.
const FOUR_BARS: u32 = 5_819;

#[test]
fn each_scene_of_the_demo_changes_what_every_track_plays() {
    let mut stage = Stage::with_demo();
    let mut heard: Vec<Vec<(u8, u8)>> = Vec::new();
    for scene in 0..4 {
        stage.tap(black(6 + scene));
        stage.play(FOUR_BARS);
        let starts = stage.starts_within(FOUR_BARS);
        for on in 0..4 {
            let mut notes = starts.clone();
            notes.retain(|(from, _)| *from == on);
            assert!(!notes.is_empty(), "track {on} in scene {scene}");
            assert!(!heard.contains(&notes), "track {on} in scene {scene}");
            heard.push(notes);
        }
    }
}

/// Plays the same scene twice from its start, the second time with the fill key down.
#[test]
fn the_fill_key_adds_notes_in_every_bar_of_every_scene_of_the_demo() {
    let counts = |starts: &[(u8, u8)]| {
        [0, 1].map(|on| starts.iter().filter(|(from, _)| *from == on).count())
    };
    for scene in 0..4 {
        let mut plain = Stage::with_demo();
        let mut filled = Stage::with_demo();
        for stage in [&mut plain, &mut filled] {
            stage.press(black(6 + scene));
        }
        filled.press(black(10));
        for bar in 0..4 {
            let without = counts(&plain.starts_within(FOUR_BARS / 4));
            let with = counts(&filled.starts_within(FOUR_BARS / 4));
            for on in 0..2 {
                assert!(
                    with[on] >= without[on] + 3,
                    "track {on}, bar {bar}, scene {scene}: {} and {}",
                    without[on],
                    with[on]
                );
            }
        }
        filled.release(black(10));
        let after = filled.starts_within(FOUR_BARS).len();
        let without = plain.starts_within(FOUR_BARS).len();
        assert!(after.abs_diff(without) <= 2, "the fill ends");
    }
}
