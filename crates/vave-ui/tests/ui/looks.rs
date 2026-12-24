//! What the screens show: texts, colours, and lengths at their places.

use vave_ui::canvas::{Area, Canvas, Colour, Pixels, ROWS, SMALL, WIDTH};
use vave_ui::{Knob, MixerRow};

use crate::stage::{Stage, black, track, white};

const YELLOW: Colour = Colour::new(255, 197, 61);
const WHITE: Colour = Colour::new(237, 238, 240);
const QUIET: Colour = Colour::new(119, 123, 132);
const INK: Colour = Colour::new(12, 14, 20);

type Rows = Vec<[u8; 2]>;

/// Draws something on an empty display.
fn drawn(draw: impl Fn(&mut Canvas<'_>)) -> Rows {
    let mut rows = Vec::new();
    for top in (0..240).step_by(ROWS) {
        let mut pixels: Pixels = [[0; WIDTH]; ROWS];
        draw(&mut Canvas::new(&mut pixels, top));
        rows.extend(pixels);
    }
    rows.into_iter().flatten().map(u16::to_be_bytes).collect()
}

/// Returns the bytes of a pixel that has a colour.
fn pixel(colour: Colour) -> [u8; 2] {
    drawn(|canvas| canvas.fill(Area::new(0, 0, 1, 1), colour))[0]
}

/// Returns whether a small text of a colour stands at `x`, with `y` as its middle, and
/// nothing else of this colour near it.
fn reads(picture: &[[u8; 2]], text: &str, (x, y): (i16, i16), colour: Colour) -> bool {
    let full = pixel(colour);
    let wanted = drawn(|canvas| canvas.text(&SMALL, text, (x, y), colour));
    let end = usize::try_from(x + SMALL.width(text) + 6).unwrap();
    let start = usize::try_from(x).unwrap();
    let rows = usize::try_from(y - 7).unwrap()..usize::try_from(y + 7).unwrap();
    let mut places = rows.flat_map(|row| (start..end).map(move |column| row * 240 + column));
    places.all(|place| (picture[place] == full) == (wanted[place] == full))
}

/// Returns the number of pixels of a colour in an area.
fn count(picture: &[[u8; 2]], area: [usize; 4], colour: Colour) -> usize {
    let [x, y, width, height] = area;
    let wanted = pixel(colour);
    let rows = picture.chunks(240).skip(y).take(height);
    let pixels = rows.flat_map(|row| &row[x..x + width]);
    pixels.filter(|found| **found == wanted).count()
}

#[test]
fn the_values_of_a_held_step_read_as_the_note_says() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.press(white(0));
    let level = |stage: &Stage, text: &str| reads(&stage.drawn_from(0), text, (22, 11), WHITE);
    let pan = |stage: &Stage, text: &str| reads(&stage.drawn_from(0), text, (81, 11), WHITE);
    assert!(level(&stage, "78"), "100 of 128 steps are 78 %");
    assert!(pan(&stage, "0"));
    stage.turn(Knob::One, 100);
    stage.turn(Knob::Two, 5);
    let right = stage.raw_notes(0, 0)[0].pan().number();
    assert!(right > 0);
    assert!(level(&stage, "100"));
    assert!(pan(&stage, &format!("R{right}")));
    stage.turn(Knob::Two, -10);
    let left = stage.raw_notes(0, 0)[0].pan().number();
    assert!(left < 0);
    assert!(pan(&stage, &format!("L{}", left.unsigned_abs())));
}

#[test]
fn a_melody_names_the_selected_note_by_its_octave() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(4));
    assert_eq!(stage.notes(2, 0)[0].2, 36);
    assert!(reads(&stage.drawn_from(0), "C2", (4, 223), YELLOW));
}

#[test]
fn a_louder_step_has_a_taller_bar() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.tap(white(0));
    let bar = |stage: &Stage| count(&stage.drawn_from(0), [36, 25, 1, 34], YELLOW);
    let of_new_note = bar(&stage);
    stage.press(white(0));
    stage.turn(Knob::One, -10);
    stage.release(white(0));
    let level = usize::from(stage.notes(0, 0)[0].3);
    assert_eq!((of_new_note, bar(&stage)), (100 / 4, level / 4));
}

#[test]
fn every_fourth_gap_between_steps_is_wider() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    let picture = stage.drawn_from(0);
    let background = pixel(INK);
    let row = &picture[40 * 240 + 31..40 * 240 + 233];
    let gaps: Vec<usize> = row
        .chunk_by(|before, after| (*before == background) == (*after == background))
        .filter(|run| run[0] == background)
        .map(<[_]>::len)
        .collect();
    assert_eq!(gaps, [1, 1, 1, 5, 1, 1, 1, 5, 1, 1, 1, 5, 1, 1, 1]);
}

#[test]
fn the_small_pages_mark_the_notes_of_the_selected_sound() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.tap(white(0));
    stage.turn(Knob::Select, 7);
    stage.tap(white(0));
    let red_and_green = |stage: &Stage, y: usize| {
        let bytes = stage.drawn_from(0)[y * 240 + 8];
        let pixel = u16::from_be_bytes(bytes);
        (pixel >> 11, pixel >> 6 & 0x1f)
    };
    let is_yellow = |stage: &Stage, y| {
        let (red, green) = red_and_green(stage, y);
        green * 3 > red * 2
    };
    assert!(!is_yellow(&stage, 8) && is_yellow(&stage, 15));
    stage.turn(Knob::Select, -7);
    assert!(is_yellow(&stage, 8) && !is_yellow(&stage, 15));
}

#[test]
fn only_the_selected_row_of_the_mixer_is_yellow() {
    let mut stage = Stage::new();
    stage.tap(black(1));
    stage.turn(Knob::Select, 2);
    for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
        stage.turn(knob, 100);
    }
    stage.turn(Knob::Select, 1);
    for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
        stage.turn(knob, 100);
    }
    stage.turn(Knob::Select, -3);
    let rows = [(36, 110), (150, 14), (166, 16), (184, 16)];
    for selected in 0..rows.len() {
        let picture = stage.drawn_from(0);
        for (row, (y, height)) in rows.into_iter().enumerate() {
            for track in 0..4 {
                let is_yellow = count(&picture, [4 + track * 59, y, 55, height], YELLOW) > 0;
                assert_eq!(is_yellow, row == selected, "row {row} of track {track}");
            }
        }
        stage.turn(Knob::Select, 1);
    }
}

#[test]
fn each_track_has_its_colour_on_the_overview() {
    let picture = Stage::new().drawn_from(0);
    let colours = [
        Colour::new(219, 75, 75),
        Colour::new(65, 166, 181),
        Colour::new(115, 218, 202),
        Colour::new(187, 154, 247),
    ];
    for (track, colour) in colours.into_iter().enumerate() {
        let area = [4 + track % 2 * 118, 4 + track / 2 * 118, 114, 114];
        for other in colours {
            let is_there = count(&picture, area, other) > 0;
            assert_eq!(is_there, other == colour, "track {track}, {other:?}");
        }
    }
}

#[test]
fn the_longest_values_of_a_melody_note_stand_apart() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(4));
    let is_apart = |stage: &Stage| {
        let picture = stage.drawn_from(0);
        let background = pixel(INK);
        [35, 86, 140, 185, 239].into_iter().all(|x| {
            let mut rows = picture.chunks(240).skip(215).take(17);
            rows.all(|row| row[x] == background)
        })
    };
    for page in [-1, 1] {
        stage.turn(Knob::Presets, page);
        for direction in [i8::MAX, i8::MIN] {
            for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
                stage.turn(knob, direction);
                stage.turn(knob, direction);
                assert!(is_apart(&stage), "page {page}, {knob:?} to {direction}");
            }
        }
    }
}

#[test]
fn the_dot_of_the_pan_moves_to_the_side_that_the_knob_turns() {
    let mut stage = Stage::new();
    stage.tap(black(1));
    stage.turn(Knob::Select, 1);
    let dot = |stage: &Stage| {
        let picture = stage.drawn_from(0);
        let row = &picture[156 * 240 + 28..156 * 240 + 56];
        let first = row.iter().position(|found| *found == pixel(YELLOW));
        28 + first.unwrap()
    };
    let centre = dot(&stage);
    stage.turn(Knob::One, i8::MIN);
    let left = dot(&stage);
    stage.turn(Knob::One, i8::MAX);
    stage.turn(Knob::One, i8::MAX);
    assert_eq!((left, centre, dot(&stage)), (30, 38, 46));
}

#[test]
fn the_buttons_of_the_mixer_show_which_track_is_muted_or_solo() {
    let mut stage = Stage::new();
    stage.tap(black(1));
    let off = Colour::new(41, 46, 66);
    let off_while_silent = Colour::new(33, 36, 49);
    let button = |letter: &str, x: i16, (back, text): (Colour, Colour)| {
        drawn(|canvas| {
            canvas.fill(Area::new(x, 211, 20, 14), back);
            let left = x + 10 - SMALL.width(letter) / 2;
            canvas.text(&SMALL, letter, (left, 218), text);
        })
    };
    let looks = |stage: &Stage| {
        let picture = stage.drawn_from(0);
        [("M", 10), ("S", 33)].map(|(letter, x)| {
            let columns = usize::try_from(x).unwrap() + 2..usize::try_from(x).unwrap() + 18;
            let shows = |colours: (Colour, Colour)| {
                let wanted = button(letter, x, colours);
                let mut rows = picture
                    .chunks(240)
                    .zip(wanted.chunks(240))
                    .skip(212)
                    .take(12);
                rows.all(|(found, wanted)| found[columns.clone()] == wanted[columns.clone()])
            };
            let is_on = shows((WHITE, INK));
            let is_off = shows((off, QUIET)) || shows((off_while_silent, QUIET));
            assert_ne!(is_on, is_off, "{letter}");
            is_on
        })
    };
    assert_eq!(looks(&stage), [false, false]);
    stage.tap(white(0));
    assert_eq!(looks(&stage), [true, false]);
    stage.tap(white(0));
    stage.tap(white(1));
    assert_eq!(looks(&stage), [false, true]);
}

#[test]
fn the_bar_of_the_level_is_as_long_as_the_level() {
    let red = Colour::new(219, 75, 75);
    let mut stage = Stage::new();
    let length = |stage: &Stage| count(&stage.drawn_from(0), [39, 19, 70, 1], red);
    stage.turn(Knob::One, i8::MAX);
    assert_eq!(length(&stage), 68, "all but the two round ends");
    stage.turn(Knob::One, -16);
    let level = stage.session.mixer().strip(track(0)).value(MixerRow::Level);
    let expected = usize::try_from(70 * level / 128).unwrap();
    assert!((20..50).contains(&expected), "{level}");
    assert_eq!(length(&stage), expected - 2);
    stage.turn(Knob::One, i8::MIN);
    assert_eq!(length(&stage), 0);
}
