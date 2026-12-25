use vave_seq::{
    ClipId, ClipIndex, ClipSettings, ClipStep, ClipSwing, Command, Condition, Edit, EditError,
    Level, Note, NoteLength, NoteNumber, Pitch, StepCount, StepLength, Tempo, TrackIndex,
};

use crate::{Session, notes::STEP_PULSES};

/// The step, the number of steps, the number, and the level of a note.
type DemoNote = (u8, u8, u8, u8);

/// The hits of a kit, one row of 16 steps for each, as levels from 1 to 9. The
/// letters from a to i are the same levels for a hit that plays only in a fill. A dot
/// is a step without a hit.
type Rows = [&'static str; 8];

const BEAT: Rows = [
    "9.........9.....",
    "....9..3.3..9..4",
    "............6...",
    "8.5.8.5.8.5.8.5.",
    "..............6.",
    "",
    "..fg..gh..fg.ghi",
    "",
];
const BUSY: Rows = [
    "9..7......9..7..",
    "....9..4.4..9.3.",
    "............7..5",
    "8585858585858585",
    "......6.......7.",
    "9...............",
    "..gh..gh..fg.56i",
    "..5...5...5.....",
];
const BREAKDOWN: Rows = [
    "9...............",
    "......e.f.g.9ghi",
    "",
    "7...7...7...7...",
    "",
    "8...............",
    "..ff..gg..4.5.6.",
    "",
];

const HALF_TIME: Rows = [
    "9.....7...8.....",
    "......fg9...fg3i",
    "........6.......",
    "8...6...8...6...",
    "..5...5...5...5.",
    "",
    "..gh......f4g.56",
    "4..4..4...4..4..",
];

const BREAK_STRAIGHT: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
const BREAK_CUT: [u8; 8] = [0, 1, 0, 3, 2, 2, 6, 3];
const BREAK_LONG: [u8; 32] = [
    0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3, 0, 0, 6, 7, 8, 9, 2, 3, 4, 5, 10, 3, 11, 12, 6, 3, 2, 2, 2,
    7,
];
const BREAK_HALF_TIME: [u8; 8] = [0, 0, 6, 7, 2, 3, 1, 1];
/// A chop between the last ones of a bar, and one that cuts off the last chop.
const BREAK_FILL: [DemoNote; 4] = [
    (5, 1, 0, 100),
    (7, 1, 0, 118),
    (13, 1, 2, 100),
    (15, 1, 2, 118),
];

const BASS: [DemoNote; 13] = [
    (0, 6, 29, 118),
    (6, 2, 29, 72),
    (10, 3, 32, 104),
    (14, 2, 36, 88),
    (16, 6, 29, 118),
    (24, 4, 27, 104),
    (28, 4, 24, 96),
    (32, 6, 25, 118),
    (38, 2, 25, 72),
    (42, 3, 29, 104),
    (46, 2, 32, 88),
    (48, 10, 27, 118),
    (60, 4, 28, 60),
];
const BASS_SHORT: [DemoNote; 6] = [
    (0, 2, 29, 118),
    (3, 1, 29, 80),
    (6, 2, 41, 108),
    (8, 2, 29, 118),
    (11, 1, 32, 72),
    (14, 2, 27, 100),
];
const BASS_LONG: [DemoNote; 2] = [(0, 15, 29, 118), (16, 15, 25, 118)];
const BASS_HALF_TIME: [DemoNote; 5] = [
    (0, 5, 29, 118),
    (6, 2, 29, 96),
    (8, 4, 24, 118),
    (12, 2, 27, 96),
    (14, 2, 32, 104),
];
const PADS: [DemoNote; 8] = [
    (0, 32, 53, 96),
    (0, 32, 60, 88),
    (0, 32, 63, 80),
    (0, 32, 67, 72),
    (32, 32, 53, 96),
    (32, 32, 61, 88),
    (32, 32, 65, 80),
    (32, 32, 72, 72),
];
const STABS: [DemoNote; 9] = [
    (0, 3, 56, 110),
    (0, 3, 60, 100),
    (0, 3, 63, 100),
    (6, 2, 56, 64),
    (6, 2, 60, 64),
    (6, 2, 63, 64),
    (11, 4, 58, 110),
    (11, 4, 61, 100),
    (11, 4, 65, 100),
];
const PADS_HIGH: [DemoNote; 6] = [
    (0, 16, 60, 88),
    (0, 16, 65, 80),
    (0, 16, 72, 72),
    (16, 16, 61, 88),
    (16, 16, 65, 80),
    (16, 16, 73, 72),
];
const BROKEN_CHORD: [DemoNote; 8] = [
    (0, 2, 53, 110),
    (2, 2, 60, 88),
    (4, 2, 63, 96),
    (6, 2, 68, 104),
    (8, 2, 67, 110),
    (10, 2, 63, 88),
    (12, 2, 60, 96),
    (14, 2, 56, 88),
];

/// Fills an empty session with a song at 165 BPM: a beat, a break, a bass, and pads.
///
/// # Errors
///
/// Returns the reason why the song refuses a note, which does not happen in an
/// empty session.
pub fn fill_with_demo(session: &mut Session) -> Result<(), EditError> {
    if let Ok(tempo) = Tempo::new(16_500) {
        session.command(Command::Tempo(tempo));
    }
    for (clip, rows) in (0..).zip([
        [BEAT, BEAT],
        [BUSY, BUSY],
        [BEAT, BREAKDOWN],
        [HALF_TIME, HALF_TIME],
    ]) {
        let is_repeated = rows[0] == rows[1];
        let pages = (0..).zip(&rows).take(if is_repeated { 1 } else { 2 });
        let notes = pages.flat_map(|(page, rows)| hits(page, rows));
        add(session, (0, clip), notes)?;
    }
    let fill = |bar: u8| {
        let notes = BREAK_FILL.into_iter();
        notes.map(move |(step, steps, chop, level)| {
            ((16 * bar + step, steps, chop, level), Condition::Fill)
        })
    };
    add(session, (1, 0), chops(&BREAK_STRAIGHT).chain(fill(0)))?;
    add(
        session,
        (1, 1),
        chops(&BREAK_LONG).chain((0..4).flat_map(fill)),
    )?;
    add(session, (1, 2), chops(&BREAK_CUT).chain(fill(0)))?;
    add(session, (1, 3), chops(&BREAK_HALF_TIME).chain(fill(0)))?;
    let melodies: [[&[DemoNote]; 4]; 2] = [
        [&BASS, &BASS_SHORT, &BASS_LONG, &BASS_HALF_TIME],
        [&PADS, &STABS, &PADS_HIGH, &BROKEN_CHORD],
    ];
    for (track, clips) in (2..).zip(melodies) {
        for (clip, notes) in (0..).zip(clips) {
            add(session, (track, clip), always(notes.iter().copied()))?;
        }
    }
    Ok(())
}

fn always(notes: impl Iterator<Item = DemoNote>) -> impl Iterator<Item = (DemoNote, Condition)> {
    notes.map(|note| (note, Condition::Always))
}

fn hits(page: u8, rows: &Rows) -> impl Iterator<Item = (DemoNote, Condition)> {
    (0..).zip(rows).flat_map(move |(hit, row)| {
        (0..).zip(row.bytes()).filter_map(move |(step, byte)| {
            let (level, condition) = match byte {
                b'1'..=b'9' => (byte - b'0', Condition::Always),
                b'a'..=b'i' => (byte - b'a' + 1, Condition::Fill),
                _ => return None,
            };
            Some(((16 * page + step, 1, hit, level * 14), condition))
        })
    })
}

fn chops(order: &[u8]) -> impl Iterator<Item = (DemoNote, Condition)> {
    let steps = (0..).step_by(2);
    always(steps.zip(order).map(|(step, chop)| (step, 2, *chop, 118)))
}

fn add(
    session: &mut Session,
    (track, clip): (u8, u8),
    notes: impl Iterator<Item = (DemoNote, Condition)>,
) -> Result<(), EditError> {
    let (Ok(track), Ok(clip)) = (TrackIndex::new(track), ClipIndex::new(clip)) else {
        return Ok(());
    };
    let clip = ClipId::new(track, clip);
    let mut last = 0;
    for ((step, steps, number, level), condition) in notes {
        last = last.max(step + steps - 1);
        let length = NoteLength::new(u16::from(steps) * STEP_PULSES);
        let (Ok(step), Ok(length), Ok(number), Ok(level)) = (
            ClipStep::new(step),
            length,
            NoteNumber::new(number),
            Level::new(level),
        ) else {
            continue;
        };
        let note = Note::new(step, length, Pitch::Note(number))
            .with_level(level)
            .with_condition(condition);
        session.edit(&Edit::Note(clip, note))?;
    }
    if let Ok(steps) = StepCount::new((last / 16 + 1) * 16) {
        let settings = ClipSettings::new(steps, StepLength::Sixteenth, ClipSwing::Follows);
        session.edit(&Edit::Settings(clip, settings))?;
    }
    Ok(())
}
