use vave_ui::canvas::{Area, Canvas, Colour, ROWS};
use vave_ui::{Button, Knob, Picture};

use crate::stage::{Stage, black, button, track, white};

#[test]
fn a_picture_without_a_change_sends_nothing() {
    let mut stage = Stage::with_demo();
    assert_eq!(stage.draw(), 240 * 240);
    assert_eq!(stage.draw(), 0);
    stage.turn(Knob::One, -4);
    let sent = stage.draw();
    assert!(
        sent > 0 && sent <= 5 * 240 * 2,
        "only the bar of the level: {sent}"
    );
}

/// Compares the display after changes with a new drawing of the same state.
#[test]
fn the_changed_regions_add_up_to_the_whole_picture() {
    let mut stage = Stage::with_demo();
    let steps: [fn(&mut Stage); 9] = [
        |stage| stage.tap(black(6)),
        |stage| stage.play(700),
        |stage| stage.tap(white(1)),
        |stage| stage.tap(black(1)),
        |stage| stage.turn(Knob::Select, 1),
        |stage| stage.tap(button(Button::Home)),
        |stage| stage.open(2, 0),
        |stage| stage.press(white(3)),
        |stage| stage.play(333),
    ];
    for step in steps {
        step(&mut stage);
        stage.draw();
        assert_eq!(stage.drawn_from(0), stage.display);
    }
}

#[test]
fn a_louder_note_in_a_melody_is_brighter_and_its_pan_changes_the_hue() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(4));
    let yellow = (0xfe27_u16).to_be_bytes();
    let mut note = |knob: Knob, detents: i8| {
        stage.turn(knob, detents);
        stage.draw();
        let inside = stage
            .display
            .chunks(240)
            .filter(|row| row[29] == yellow && row[31] != yellow)
            .nth(5);
        let pixel = u16::from_be_bytes(inside.unwrap()[35]);
        [pixel >> 11, pixel >> 6 & 0x1f, pixel & 0x1f]
    };
    let _ = note(Knob::Two, 0);
    let brightness = |colour: [u16; 3]| colour.iter().sum::<u16>();
    let quiet = note(Knob::One, -100);
    let loud = note(Knob::One, 100);
    let left = note(Knob::Two, -100);
    let right = note(Knob::Two, 100);
    assert!(brightness(quiet) < brightness(loud));
    assert!(
        left[2] > left[0] && right[0] > right[2],
        "{left:?} {right:?}"
    );
}

/// The name of a screen, and how to open it.
type View = (&'static str, fn(&mut Stage));

/// The checksums of the pictures in the next test, in the order of its views. A change
/// of what a screen shows changes them. Look at the new picture before a new checksum
/// goes in here.
const CHECKSUMS: [u32; 9] = [
    0x2920_897a,
    0x2543_5b6a,
    0x3593_45a3,
    0xd3ce_25e6,
    0xfc93_7574,
    0x25fb_eac3,
    0x0754_70a2,
    0xf672_94b8,
    0x53c3_1fd3,
];

fn checksum(picture: &[[u8; 2]]) -> u32 {
    let bytes = picture.as_flattened().iter();
    bytes.fold(0x811c_9dc5, |sum, byte| {
        (sum ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    })
}

/// Draws every screen in strips that start elsewhere, so that a shape which is left
/// out of a strip that it touches shows. Also compares each picture with the one that
/// was looked at.
#[test]
fn no_screen_depends_on_where_its_strips_start() {
    let views: [View; 9] = [
        ("overview", |stage| {
            stage.tap(black(6));
            stage.play(2_000);
            stage.tap(black(7));
        }),
        ("mixer", |stage| {
            stage.tap(black(1));
            stage.tap(white(0));
            stage.tap(white(5));
            stage.turn(Knob::Select, 1);
            stage.turn(Knob::Three, -20);
        }),
        ("effects", |stage| stage.tap(black(2))),
        ("kit", |stage| stage.tap(button(Button::Edit))),
        ("synthesizer", |stage| {
            stage.turn(Knob::Select, 2);
            stage.tap(button(Button::Edit));
            stage.press(white(3));
        }),
        ("drum steps", |stage| {
            stage.open(0, 0);
            stage.press(white(0));
        }),
        ("chops", |stage| {
            stage.open(1, 3);
            for chop in 0..16 {
                stage.tap(white(chop));
                stage.turn(Knob::Select, 1);
            }
        }),
        ("melody", |stage| stage.open(3, 0)),
        ("low melody", |stage| {
            stage.open(2, 0);
            stage.press(white(0));
            stage.turn(Knob::Select, 20);
            stage.turn(Knob::Algorithm, i8::MIN);
        }),
    ];
    let mut pictures = Vec::new();
    for (name, open) in views {
        let mut stage = Stage::with_demo();
        open(&mut stage);
        let picture = stage.drawn_from(0);
        for first in -7..0 {
            assert!(stage.drawn_from(first) == picture, "{name} from {first}");
        }
        assert!(
            !pictures.contains(&picture),
            "{name} looks like another one"
        );
        pictures.push(picture);
    }
    let checksums: Vec<u32> = pictures.iter().map(|picture| checksum(picture)).collect();
    assert_eq!(checksums, CHECKSUMS);
}

#[test]
fn a_forgotten_picture_is_sent_again() {
    let mut stage = Stage::with_demo();
    stage.draw();
    stage.forget_picture();
    assert_eq!(stage.draw(), 240 * 240);
}

#[test]
fn the_page_and_the_rows_of_a_melody_follow_the_selected_step() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.tap(white(0));
    let near = stage.drawn_from(0);
    stage.turn(Knob::Select, 20);
    let far = stage.drawn_from(0);
    let selected = near[240 * 4 + 30];
    let frames = |picture: &[[u8; 2]]| [30, 90].map(|x| picture[240 * 4 + x] == selected);
    assert_eq!(
        (frames(&near), frames(&far)),
        ([true, false], [false, true])
    );
    stage.turn(Knob::Select, -20);
    assert_eq!(stage.drawn_from(0), near);
    stage.turn(Knob::Select, 1);
    stage.turn(Knob::Algorithm, 60);
    stage.turn(Knob::Select, -1);
    let is_marked = |picture: &[[u8; 2]]| {
        let rows = picture.chunks(240).skip(22).take(190);
        rows.filter(|row| row[10] == selected).count() == 12
    };
    assert!(
        is_marked(&stage.drawn_from(0)),
        "the note scrolls into view"
    );
}

#[test]
fn a_melody_scrolls_by_a_row_an_octave_or_to_its_highest_note() {
    let first_marked = |stage: &Stage| {
        let picture = stage.drawn_from(0);
        let yellow = (0xfe27_u16).to_be_bytes();
        let mut rows = picture.chunks(240).enumerate().skip(22);
        rows.find(|(_, row)| row[10] == yellow).map(|(row, _)| row)
    };
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.tap(white(0));
    let row = first_marked(&stage).unwrap();
    stage.tap(button(Button::OctaveDown));
    assert_eq!(first_marked(&stage), Some(row - 12 * 13));
    stage.turn(Knob::Algorithm, 3);
    assert_eq!(first_marked(&stage), Some(row - 9 * 13));

    let mut stage = Stage::with_demo();
    stage.open(3, 0);
    let highest_at_the_first_step = row - 13 * 13 + (72 + 2 - 67) * 13;
    assert_eq!(first_marked(&stage), Some(highest_at_the_first_step));
}

#[test]
fn a_meter_falls_slowly_to_nothing() {
    let mut stage = Stage::new();
    stage.tap(black(1));
    let silent = stage.drawn_from(0);
    stage.session.set_peak(track(0), 1.0);
    let loud = stage.drawn_from(0);
    assert_ne!(loud, silent);
    for _ in 0..64 {
        stage.session.set_peak(track(0), 0.0);
    }
    let falling = stage.drawn_from(0);
    assert!(falling != silent && falling != loud);
    for _ in 0..64 {
        stage.session.set_peak(track(0), 0.0);
    }
    assert_eq!(stage.drawn_from(0), silent);
}

#[test]
fn a_change_of_any_channel_or_of_the_order_of_pixels_is_sent() {
    let looks: [fn(i16) -> Colour; 5] = [
        |_| Colour::new(0, 0, 0),
        |_| Colour::new(128, 0, 0),
        |_| Colour::new(0, 0, 128),
        |x| Colour::new(0, 0, if x % 2 == 0 { 8 } else { 16 }),
        |x| Colour::new(0, 0, if x % 2 == 0 { 16 } else { 8 }),
    ];
    let mut picture = Picture::new();
    for look in looks {
        for _ in 0..Picture::STRIPS {
            let mut sent = 0;
            let draw = |canvas: &mut Canvas<'_>| {
                for x in 0..240 {
                    canvas.fill(Area::new(x, 0, 1, 240), look(x));
                }
            };
            picture.draw_next(draw, |region| sent += region.bytes().len());
            assert_eq!(sent, 240 * ROWS * 2);
        }
    }
}
