//! What each screen shows.

use core::fmt::{self, Write as _};

use vave_mod::Norm;
use vave_seq::{ClipId, ClipIndex, Condition, Level, Note, NoteNumber, TrackIndex};

use crate::{
    Control, Interface, Key, MixerRow, Screen, Send, Session, Time, TrackKind,
    canvas::{Area, Canvas, Colour, Icon, LARGE, SMALL},
    control::Place,
    interface::MELODY_ROWS,
    mixer::FULL,
    notes::{self, NotePlace, PAGE_STEPS, PAGES, ValuePage},
    shapes,
    theme::{self, TrackShades},
};

const KIT_ICONS: [(&Icon, &Icon); 8] = [
    (&shapes::KICK, &shapes::LARGE_KICK),
    (&shapes::SNARE, &shapes::LARGE_SNARE),
    (&shapes::CLAP, &shapes::LARGE_CLAP),
    (&shapes::CLOSED, &shapes::LARGE_CLOSED),
    (&shapes::OPEN, &shapes::LARGE_OPEN),
    (&shapes::CYMBAL, &shapes::LARGE_CYMBAL),
    (&shapes::TOM, &shapes::LARGE_TOM),
    (&shapes::BELL, &shapes::LARGE_BELL),
];

/// The distance between the edges of the display and the shapes, and between shapes.
const GAP: i16 = 4;
/// The distance from one column of four to the next one, and the width of a column.
const COLUMN: i16 = 59;
const COLUMN_WIDTH: i16 = COLUMN - GAP;

/// The radii of the corners of a panel, a narrow panel, a clip or a button, and a
/// small shape.
const PANEL_RADIUS: i16 = 13;
const CARD_RADIUS: i16 = 11;
const CLIP_RADIUS: i16 = 7;
const SMALL_RADIUS: i16 = 5;
const KEY_RADIUS: i16 = 2;

/// The first row of the steps in a step editor.
const STEPS_TOP: i16 = 25;
const MELODY_ROW_HEIGHT: i16 = 13;

/// A short text that is made while drawing. Characters without a place are lost.
#[derive(Clone, Copy, Debug, Default)]
struct Label {
    bytes: [u8; 8],
    length: usize,
}

impl Label {
    fn new(arguments: fmt::Arguments<'_>) -> Self {
        let mut label = Self::default();
        let written = label.write_fmt(arguments);
        written.map_or_else(|_| Self::default(), |()| label)
    }

    fn as_str(&self) -> &str {
        let bytes = self.bytes.get(..self.length).unwrap_or_default();
        core::str::from_utf8(bytes).unwrap_or_default()
    }
}

impl fmt::Write for Label {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            if let Some(place) = self.bytes.get_mut(self.length) {
                *place = byte;
                self.length += 1;
            }
        }
        Ok(())
    }
}

pub(crate) fn screen(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, now: Time) {
    canvas.clear(theme::BACKGROUND);
    match interface.screen() {
        Screen::Overview => overview(canvas, interface, session, now),
        Screen::Mixer => mixer(canvas, interface, session),
        Screen::Effects => placeholder(canvas, Some(&shapes::EFFECTS)),
        Screen::Macros => placeholder(canvas, Some(&shapes::MACROS)),
        Screen::FirstFree | Screen::SecondFree => placeholder(canvas, None),
        Screen::Track => track(canvas, interface, session, now),
        Screen::Steps => match Session::kind(interface.track()) {
            TrackKind::Synthesizer => melody(canvas, interface, session),
            kind => hits(canvas, interface, session, kind),
        },
    }
}

/// Draws a panel. A selected one has a line around it, with a gap in between.
fn card(canvas: &mut Canvas<'_>, area: Area, radius: i16, is_selected: bool, colour: Colour) {
    if !canvas.shows(area.y - 2, area.height + 4) {
        return;
    }
    if is_selected {
        canvas.rounded(area.inset(-2), radius + 2, theme::SELECTED);
        canvas.rounded(area.inset(1), radius - 1, theme::BACKGROUND);
        canvas.rounded(area.inset(2), radius - 2, colour);
    } else {
        canvas.rounded(area, radius, colour);
    }
}

/// Writes a text around a column.
fn text_around(canvas: &mut Canvas<'_>, text: &str, (x, y): (i16, i16), colour: Colour) {
    canvas.text(&SMALL, text, (x - SMALL.width(text) / 2, y), colour);
}

/// Writes a text that ends before a column.
fn text_before(canvas: &mut Canvas<'_>, text: &str, (x, y): (i16, i16), colour: Colour) {
    canvas.text(&SMALL, text, (x - SMALL.width(text), y), colour);
}

fn placeholder(canvas: &mut Canvas<'_>, icon: Option<&Icon>) {
    canvas.rounded(Area::new(72, 72, 96, 96), 20, theme::PANEL);
    if let Some(icon) = icon {
        canvas.icon(icon, (96, 96), theme::PLACEHOLDER);
    }
}

const fn track_icon(kind: TrackKind) -> &'static Icon {
    match kind {
        TrackKind::Drums => &shapes::DRUM_TRACK,
        TrackKind::Sampler => &shapes::SAMPLER_TRACK,
        TrackKind::Synthesizer => &shapes::SYNTH_TRACK,
    }
}

fn overview(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, now: Time) {
    const SIZE: i16 = 114;
    for track in TrackIndex::all() {
        let number = i16::from(track.number());
        let x = GAP + number % 2 * (SIZE + GAP);
        let y = GAP + number / 2 * (SIZE + GAP);
        if !canvas.shows(y - 2, SIZE + 4) {
            continue;
        }
        let colour = theme::track(track).full;
        let is_selected = track == interface.track();
        let area = Area::new(x, y, SIZE, SIZE);
        card(canvas, area, PANEL_RADIUS, is_selected, theme::PANEL);
        canvas.icon(track_icon(Session::kind(track)), (x + 9, y + 7), colour);
        let level = session.mixer().strip(track).value(MixerRow::Level);
        slider(canvas, (x + 35, y + 14, 70), level, theme::RAISED, colour);
        for clip in ClipIndex::all() {
            let place = i16::from(clip.number());
            let area = Area::new(x + 8 + place % 2 * 51, y + 30 + place / 2 * 40, 47, 36);
            if canvas.shows(area.y, area.height) {
                clip_square(canvas, session, ClipId::new(track, clip), area, now);
            }
        }
    }
}

/// Draws a value as the filled part of a horizontal line.
fn slider(
    canvas: &mut Canvas<'_>,
    (x, y, width): (i16, i16, i16),
    value: i16,
    back: Colour,
    colour: Colour,
) {
    canvas.rounded(Area::new(x, y, width, 4), 2, back);
    if value > 0 {
        let filled = (width * value / FULL).max(4);
        canvas.rounded(Area::new(x, y, filled, 4), 2, colour);
    }
}

fn clip_square(canvas: &mut Canvas<'_>, session: &Session, clip: ClipId, area: Area, now: Time) {
    let shades = theme::track(clip.track());
    let is_waiting = session.waiting(clip.track()) == Some(clip.clip());
    if let Some(position) = session.position(clip) {
        let progress = position.progress().steps();
        let whole = (progress.into(), Norm::ONE.steps().into());
        canvas.frame(area, CLIP_RADIUS, 2, shades.rest);
        canvas.frame_part(area, (CLIP_RADIUS, 2), theme::TEXT, whole);
        canvas.rounded(area.inset(4), CLIP_RADIUS - 3, shades.full);
        small_notes(canvas, session, clip, area.inset(7), theme::INK);
    } else if session.has_notes(clip) {
        let back = if is_waiting && now.is_blink_on() {
            shades.waiting
        } else {
            shades.clip
        };
        canvas.rounded(area, CLIP_RADIUS, back);
        if !is_waiting {
            small_notes(canvas, session, clip, area.inset(7), shades.full);
        }
    } else {
        canvas.rounded(area, CLIP_RADIUS, theme::EMPTY_OUTLINE);
        canvas.rounded(area.inset(1), CLIP_RADIUS - 1, theme::BACKGROUND);
    }
    if is_waiting {
        canvas.icon(&shapes::PLAY, (area.x + 12, area.y + 6), theme::TEXT);
    }
}

/// Draws the notes of a clip as small lines that fill an area.
fn small_notes(
    canvas: &mut Canvas<'_>,
    session: &Session,
    clip: ClipId,
    area: Area,
    colour: Colour,
) {
    let view = session.clip(clip);
    let numbers = || {
        let numbers = view.notes().filter_map(notes::number);
        numbers.map(|number| i16::from(number.number()))
    };
    let sounds = i16::from(Session::kind(clip.track()).sounds());
    let (top, rows) = if sounds == 0 {
        let highest = numbers().max().unwrap_or_default();
        let lowest = numbers().min().unwrap_or_default();
        let rows = (highest - lowest + 1).max(9);
        (highest + (rows - (highest - lowest + 1)) / 2, rows)
    } else {
        (0, sounds)
    };
    let (width, height) = (area.width * 16, area.height * 16);
    let thickness = (height / rows - 12).clamp(26, 44);
    let pulses = i32::from(view.settings().pulses());
    let column = |pulse: u16| {
        let column = (i32::from(pulse) * i32::from(width)).checked_div(pulses);
        i16::try_from(column.unwrap_or_default()).map_or(width, |column| column.min(width))
    };
    for note in view.notes() {
        let Some(number) = notes::number(note) else {
            continue;
        };
        let row = (top - i16::from(number.number())).abs().min(rows - 1);
        let y = area.y * 16 + row * ((height - thickness) / (rows - 1).max(1));
        let (left, right) = (column(notes::start(note)), column(notes::end(note)));
        let length = (right - left - 10).max(18);
        canvas.fine(Area::new(area.x * 16 + left, y, length, thickness), colour);
    }
}

fn mixer(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    for track in TrackIndex::all() {
        channel(canvas, session, track, interface.mixer_row());
    }
}

/// Draws a channel of the mixer. The controls that the knobs change are yellow.
fn channel(canvas: &mut Canvas<'_>, session: &Session, track: TrackIndex, selected: MixerRow) {
    const TOP: i16 = 41;
    const HEIGHT: i16 = 96;
    const BOTTOM: i16 = TOP + HEIGHT;
    let x = GAP + i16::from(track.number()) * COLUMN;
    let strip = session.mixer().strip(track);
    let is_heard = session.mixer().is_heard(track);
    let shades = theme::track(track);
    let (colour, panel, back) = if is_heard {
        (shades.full, theme::PANEL, theme::RAISED)
    } else {
        (shades.silent, theme::QUIET_PANEL, theme::QUIET_RAISED)
    };
    let colour_of = |row: MixerRow| {
        if row == selected {
            theme::SELECTED
        } else {
            colour
        }
    };
    canvas.rounded(
        Area::new(x, GAP, COLUMN_WIDTH, 232),
        PANEL_RADIUS - 1,
        panel,
    );
    canvas.icon(track_icon(Session::kind(track)), (x + 18, 12), colour);

    let y = BOTTOM - 4 - strip.value(MixerRow::Level) * (HEIGHT / 8 - 1) / (FULL / 8);
    canvas.rounded(Area::new(x + 16, TOP, 6, HEIGHT), 3, back);
    canvas.rounded(Area::new(x + 16, y, 6, BOTTOM - y), 3, colour);
    let handle = if selected == MixerRow::Level {
        theme::SELECTED
    } else {
        theme::TEXT
    };
    canvas.rounded(Area::new(x + 7, y - 5, 24, 11), SMALL_RADIUS, handle);
    canvas.fill(
        Area::new(x + 13, y, 12, 1),
        theme::BACKGROUND.mixed(handle, 90),
    );

    let lit = i16::from(session.peak(track)) * (HEIGHT / 8) / (FULL / 8);
    canvas.rounded(Area::new(x + 39, TOP, 6, HEIGHT), 3, back);
    if is_heard && lit > 0 {
        canvas.rounded(Area::new(x + 39, BOTTOM - lit, 6, lit), 3, colour);
    }

    let pan_colour = colour_of(MixerRow::Pan);
    canvas.icon(&shapes::PAN, (x + 7, 150), pan_colour);
    canvas.rounded(Area::new(x + 25, 154, 24, 4), 2, back);
    let dot = x + 33 + strip.value(MixerRow::Pan) * 8 / FULL;
    canvas.rounded(Area::new(dot, 152, 8, 8), 4, pan_colour);
    for (icon, send, row, y) in [
        (&shapes::DELAY, Send::Delay, MixerRow::Delay, 168),
        (&shapes::REVERB, Send::Reverb, MixerRow::Reverb, 186),
    ] {
        let colour = colour_of(row);
        canvas.icon(icon, (x + 7, y), colour);
        slider(canvas, (x + 25, y + 4, 24), strip.send(send), back, colour);
    }

    for (letter, is_on, x) in [("M", strip.is_muted, x + 6), ("S", strip.is_solo, x + 29)] {
        let (button, text) = if is_on {
            (theme::TEXT, theme::INK)
        } else {
            (back, theme::QUIET_TEXT)
        };
        canvas.rounded(Area::new(x, 208, 20, 20), CLIP_RADIUS, button);
        text_around(canvas, letter, (x + 10, 218), text);
    }
}

/// Draws the sounds of a kit or a sampler, or the keyboard of a synthesizer.
fn track(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, now: Time) {
    let kind = Session::kind(interface.track());
    let shades = theme::track(interface.track());
    let sounds = i16::from(kind.sounds());
    if sounds == 0 {
        keyboard(canvas, interface, session, now, shades);
        return;
    }
    let rows = sounds / 4;
    let distance = 236 / rows;
    for sound in 0..sounds {
        let (x, y) = (GAP + sound % 4 * COLUMN, GAP + sound / 4 * distance);
        let area = Area::new(x, y, COLUMN_WIDTH, distance - GAP);
        if !canvas.shows(y - 2, distance) {
            continue;
        }
        let is_selected = sound == i16::from(interface.sound());
        let (back, text) = if is_selected {
            (theme::RAISED, theme::SELECTED)
        } else {
            (theme::PANEL, theme::QUIET_TEXT)
        };
        card(canvas, area, CARD_RADIUS, is_selected, back);
        let number = Label::new(format_args!("{}", sound + 1));
        let number = number.as_str();
        let icons = usize::try_from(sound)
            .ok()
            .and_then(|sound| KIT_ICONS.get(sound))
            .filter(|_| kind == TrackKind::Drums);
        if let Some((_, large)) = icons {
            text_before(canvas, number, (x + 47, y + 13), text);
            canvas.icon(large, (x + 10, y + 40), shades.full);
        } else {
            let left = x + (COLUMN_WIDTH - LARGE.width(number)) / 2;
            canvas.text(&LARGE, number, (left, y + area.height / 2), text);
        }
    }
}

fn keyboard(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    now: Time,
    shades: &TrackShades,
) {
    const TOP: i16 = 70;
    const WIDTH: i16 = 14;
    let lights = interface.lights(session, now);
    let area = Area::new(GAP, GAP, 232, 232);
    canvas.rounded(area, PANEL_RADIUS, theme::PANEL);
    canvas.icon(&shapes::LARGE_SYNTH_TRACK, (104, 22), shades.full);
    let colour = |key: Key, colour: Colour| {
        if lights.is_on(Control::Key(key)) {
            shades.full
        } else {
            colour
        }
    };
    for (whites, key) in (0..).zip((0..).map_while(Key::white)) {
        let area = Area::new(8 + whites * WIDTH, TOP, WIDTH - 1, 110);
        canvas.rounded(area, 4, colour(key, theme::WHITE_KEY));
    }
    for key in (0..).map_while(Key::black) {
        let before = Key::all().filter(|other| {
            other.number() < key.number() && matches!(other.place(), Place::White(_))
        });
        let before = i16::try_from(before.count()).unwrap_or_default();
        let area = Area::new(8 + before * WIDTH - 5, TOP - 1, 9, 68);
        canvas.rounded(area.inset(-1), 4, theme::PANEL);
        canvas.rounded(area, 3, colour(key, theme::BLACK_KEY));
    }
    let (lowest, highest) = interface.key_range();
    let (lowest, highest) = (note_name(lowest), note_name(highest));
    canvas.text(&SMALL, lowest.as_str(), (12, 200), theme::TEXT);
    text_before(canvas, highest.as_str(), (228, 200), theme::TEXT);
}

/// The width of a step in a step editor.
const STEP_WIDTH: i16 = 11;

/// Returns the column of a step of the page in view.
fn column(step: u8) -> i16 {
    let step = i16::from(step);
    31 + step * 12 + step / 4 * 4
}

/// Returns the step of a clip that plays now.
fn played_step(session: &Session, clip: ClipId) -> Option<u8> {
    let position = session.position(clip)?;
    Some(position.step().number())
}

/// Draws the four pages of a clip in small, with a line around the one in view.
/// `look` returns the row of a note, from 0 to 112 sixteenths of a pixel, and its
/// colour.
fn pages(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    look: impl Fn(Note, NoteNumber) -> (i16, Colour),
) {
    if !canvas.shows(0, 21) {
        return;
    }
    let clip = interface.clip();
    let clip_steps = session.clip(clip).settings().steps().number();
    for page in 0..PAGES {
        let is_in_view = page == interface.page();
        let back = if is_in_view {
            theme::RAISED
        } else if page * PAGE_STEPS < clip_steps {
            theme::PANEL
        } else {
            theme::QUIET_PANEL
        };
        let area = Area::new(GAP + i16::from(page) * COLUMN, 5, COLUMN_WIDTH, 13);
        card(canvas, area, SMALL_RADIUS, is_in_view, back);
    }
    let place = |step: u16| {
        let step = i16::try_from(step).unwrap_or_default();
        (GAP + 3 + step / 16 * COLUMN) * 16 + step % 16 * 49
    };
    for note in session.clip(clip).notes() {
        let Some(number) = notes::number(note) else {
            continue;
        };
        let (row, colour) = look(note, number);
        let first = u16::from(note.step().number());
        let end = (first + notes::steps(note)).min(64);
        for step in first..end {
            let width = if step + 1 == end { 36 } else { 49 };
            canvas.fine(Area::new(place(step), 120 + row, width, 20), colour);
        }
    }
    if let Some(step) = played_step(session, clip) {
        let x = place(step.into()) / 16;
        canvas.rounded(Area::new(x - 1, 2, 4, 19), 2, theme::BACKGROUND);
        canvas.rounded(Area::new(x, 2, 2, 19), 1, theme::TEXT);
    }
}

/// Draws the step editor of a clip whose rows are drum hits or chops.
fn hits(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, kind: TrackKind) {
    let clip = interface.clip();
    let selected = interface.sound();
    let held = interface.held_notes().last();
    if let Some(note) = held.and_then(|held| notes::get(session, held)) {
        values(canvas, interface, note, 11, [4, 63, 122, 181]);
    } else {
        let last = i16::from(kind.sounds().max(2)) - 1;
        let colour = theme::track(clip.track()).full;
        pages(canvas, interface, session, |_, number| {
            let row = i16::from(number.number()) * 112 / last;
            let is_selected = number.number() == selected;
            (row, if is_selected { theme::SELECTED } else { colour })
        });
    }

    let is_shown = |sound: u8| {
        let mut numbers = session.clip(clip).notes().filter_map(notes::number);
        kind == TrackKind::Drums
            || sound == selected
            || numbers.any(|number| number.number() == sound)
    };
    let shown = (0..kind.sounds()).filter(|sound| is_shown(*sound));
    let others = i16::try_from(shown.clone().count()).unwrap_or(i16::MAX) - 1;
    let row_height = 180_i16
        .checked_div(others)
        .map_or(25, |height| height.min(25));
    let selected_height = (211 - others * row_height).min(36);
    let mut y = STEPS_TOP;
    for sound in shown {
        let height = if sound == selected {
            selected_height
        } else {
            row_height
        };
        if canvas.shows(y - 2, height + 2) {
            hit_row(canvas, interface, session, sound, (y, height - 2));
        }
        y += height;
    }
}

fn hit_row(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    sound: u8,
    (y, height): (i16, i16),
) {
    let clip = interface.clip();
    let is_selected = sound == interface.sound();
    let colour = theme::track(clip.track()).full;
    let front = if is_selected {
        canvas.rounded(Area::new(3, y, 25, height), 8, theme::SELECTED);
        theme::INK
    } else {
        colour
    };
    if Session::kind(clip.track()) == TrackKind::Drums {
        if let Some((icon, _)) = KIT_ICONS.get(usize::from(sound)) {
            canvas.icon(icon, (6, y + (height - 19) / 2), front);
        }
    } else {
        let number = Label::new(format_args!("{}", sound + 1));
        text_around(canvas, number.as_str(), (16, y + height / 2), front);
    }
    let played = played_step(session, clip);
    let first = interface.page() * PAGE_STEPS;
    for step in 0..PAGE_STEPS {
        let back = if played == Some(first + step) {
            theme::PLAYED_STEP
        } else {
            match (is_selected, step / 4 % 2 == 1) {
                (true, _) => theme::SELECTED_STEP,
                (false, true) => theme::OTHER_STEP,
                (false, false) => theme::STEP,
            }
        };
        canvas.fill(Area::new(column(step), y, STEP_WIDTH, height), back);
    }
    for note in session.clip(clip).notes() {
        let number = notes::number(note).map(NoteNumber::number);
        let step = note.step().number().checked_sub(first);
        let Some(step) = step.filter(|step| *step < PAGE_STEPS && number == Some(sound)) else {
            continue;
        };
        let colour = if played == Some(first + step) {
            theme::TEXT
        } else if is_selected {
            theme::SELECTED
        } else {
            colour
        };
        let level = i16::from(note.level().number());
        let bar = ((height - 2) * level / FULL).max(2);
        let x = column(step);
        canvas.fill(
            Area::new(x + 1, y + height - 1 - bar, STEP_WIDTH - 2, bar),
            colour,
        );
        let is_held = |held: NotePlace| held.step == note.step() && held.number.number() == sound;
        if interface.held_notes().any(is_held) {
            canvas.frame(
                Area::new(x - 2, y - 2, STEP_WIDTH + 4, height + 4),
                3,
                2,
                theme::TEXT,
            );
        }
    }
}

/// Draws the step editor of a melody.
fn melody(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let clip = interface.clip();
    let top = i16::from(interface.top());
    let is_selected = |note: Note| {
        let number = notes::number(note);
        let is_held = |held: NotePlace| held.step == note.step() && Some(held.number) == number;
        notes::covers(note, interface.step()) || interface.held_notes().any(is_held)
    };
    pages(canvas, interface, session, |note, number| {
        let below = top - i16::from(number.number());
        let colour = theme::note(note.level(), note.pan());
        ((below * 8).clamp(0, 112), colour)
    });

    for (row, y) in
        (0..MELODY_ROWS).zip((STEPS_TOP..).step_by(MELODY_ROW_HEIGHT.unsigned_abs().into()))
    {
        if canvas.shows(y, MELODY_ROW_HEIGHT) {
            let number = interface.top().saturating_sub(row);
            let mut notes = session.clip(clip).notes();
            let is_lit = notes.any(|note| {
                notes::number(note).map(NoteNumber::number) == Some(number) && is_selected(note)
            });
            melody_row(canvas, interface, session, (number, y), is_lit);
        }
    }
    for is_drawn_selected in [false, true] {
        for note in session.clip(clip).notes() {
            if is_selected(note) == is_drawn_selected {
                melody_note(canvas, interface, note, is_drawn_selected);
            }
        }
    }

    let held = interface.held_notes().last();
    let held = held.and_then(|held| notes::get(session, held));
    let shown = held.or_else(|| session.clip(clip).notes().find(|note| is_selected(*note)));
    if let Some(note) = shown {
        let number = notes::number(note).map_or(0, NoteNumber::number);
        canvas.text(
            &SMALL,
            note_name(number).as_str(),
            (4, 223),
            theme::SELECTED,
        );
        values(canvas, interface, note, 223, [36, 87, 141, 186]);
    }
}

fn melody_row(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    (number, y): (u8, i16),
    is_lit: bool,
) {
    let is_black = matches!(number % 12, 1 | 3 | 6 | 8 | 10);
    let (lowest, highest) = interface.key_range();
    let key = match (is_lit, (lowest..=highest).contains(&number)) {
        (true, _) => theme::SELECTED,
        (false, true) => theme::WHITE_KEY,
        (false, false) => theme::FAR_WHITE_KEY,
    };
    let height = MELODY_ROW_HEIGHT - 1;
    canvas.rounded(Area::new(GAP, y, 23, height), KEY_RADIUS, key);
    if is_black && !is_lit {
        canvas.rounded(Area::new(GAP, y, 15, height), KEY_RADIUS, theme::BACKGROUND);
        canvas.rounded(Area::new(GAP, y, 14, height), KEY_RADIUS, theme::BLACK_KEY);
    }
    if number.is_multiple_of(12) {
        let name = note_name(number);
        text_around(canvas, name.as_str(), (16, y + height / 2), theme::INK);
    }
    let played = played_step(session, interface.clip());
    let first = interface.page() * PAGE_STEPS;
    for step in 0..PAGE_STEPS {
        let back = if played == Some(first + step) {
            theme::PLAYED_STEP
        } else if first + step == interface.step().number() {
            theme::SELECTED_STEP
        } else if is_black {
            theme::BLACK_KEY_STEP
        } else if step / 4 % 2 == 1 {
            theme::OTHER_STEP
        } else {
            theme::STEP
        };
        canvas.fill(Area::new(column(step), y, STEP_WIDTH, height), back);
    }
}

fn melody_note(canvas: &mut Canvas<'_>, interface: &Interface, note: Note, is_selected: bool) {
    let Some(number) = notes::number(note) else {
        return;
    };
    let row = i16::from(interface.top()) - i16::from(number.number());
    let first = u16::from(interface.page() * PAGE_STEPS);
    let start = u16::from(note.step().number());
    let end = start + notes::steps(note);
    let page_end = first + u16::from(PAGE_STEPS);
    if !(0..i16::from(MELODY_ROWS)).contains(&row) || end <= first || start >= page_end {
        return;
    }
    let step = |step: u16| column(u8::try_from(step - first).unwrap_or_default());
    let (left, right) = (
        step(start.max(first)),
        step(end.min(page_end) - 1) + STEP_WIDTH,
    );
    let y = STEPS_TOP + row * MELODY_ROW_HEIGHT;
    let area = Area::new(left, y, right - left, MELODY_ROW_HEIGHT - 1);
    let colour = theme::note(note.level(), note.pan());
    if is_selected {
        canvas.rounded(area.inset(-3), 3, theme::SELECTED);
        canvas.fill(area.inset(-1), theme::INK);
    }
    canvas.fill(area, colour);
}

fn note_name(number: u8) -> Label {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let name = NAMES.get(usize::from(number % 12)).unwrap_or(&"");
    Label::new(format_args!("{name}{}", i16::from(number / 12) - 1))
}

/// Writes the values of a note that knobs 1 to 4 change, each from one of the columns
/// on. The row `y` is their middle.
fn values(canvas: &mut Canvas<'_>, interface: &Interface, note: Note, y: i16, columns: [i16; 4]) {
    if !canvas.shows(y - 8, 16) {
        return;
    }
    let colour = theme::track(interface.track()).full;
    let page = interface.value_page();
    let icons = match page {
        ValuePage::Sound => [
            &shapes::LEVEL,
            &shapes::NOTE_PAN,
            &shapes::ENGINE_VALUE,
            &shapes::CHANCE,
        ],
        ValuePage::Rhythm => [
            &shapes::MICRO_TIMING,
            &shapes::REPEATS,
            &shapes::CONDITION,
            &shapes::FINE_OFFSET,
        ],
    };
    for ((number, x), icon) in (0..4).zip(columns).zip(icons) {
        canvas.icon(icon, (x, y - 7), colour);
        let label = value(note, page, number);
        canvas.text(&SMALL, label.as_str(), (x + 18, y), theme::TEXT);
    }
}

fn value(note: Note, page: ValuePage, number: u8) -> Label {
    match (page, number) {
        (ValuePage::Sound, 0) => {
            let percent = u16::from(note.level().number()) * 100 / u16::from(Level::FULL.number());
            Label::new(format_args!("{percent}"))
        }
        (ValuePage::Sound, 1) => match note.pan().number() {
            0 => Label::new(format_args!("0")),
            pan @ 1.. => Label::new(format_args!("R{pan}")),
            pan => Label::new(format_args!("L{}", pan.unsigned_abs())),
        },
        (ValuePage::Sound, 2) => Label::new(format_args!("{:+}", note.engine_value().number())),
        (ValuePage::Sound, _) => Label::new(format_args!("{}%", note.chance().number())),
        (ValuePage::Rhythm, 0) => Label::new(format_args!("{:+}", note.micro_timing())),
        (ValuePage::Rhythm, 1) => Label::new(format_args!("x{}", note.repeats().count())),
        (ValuePage::Rhythm, 2) => match note.condition() {
            Condition::Always => Label::new(format_args!("-")),
            Condition::Fill => Label::new(format_args!("F")),
            Condition::NotFill => Label::new(format_args!("!F")),
            Condition::FirstPass => Label::new(format_args!("1st")),
            Condition::NotFirstPass => Label::new(format_args!("!1st")),
            Condition::Cycle(cycle) => {
                Label::new(format_args!("{}:{}", cycle.pass(), cycle.passes()))
            }
        },
        (ValuePage::Rhythm, _) => Label::new(format_args!("{:+}", note.fine_offset().number())),
    }
}
