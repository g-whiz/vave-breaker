use core::hint::black_box;

use vave_mod::{Interpolation, LaneIndex, ParameterIndex};
use vave_seq::{
    BuiltInTuning, ClipId, ClipIndex, ClipSettings, ClipStep, ClipSwing, Clock, Edit, History, Key,
    LaneSettings, Note, Other, PhantomStep, Pitch, Song, SongTime, StepCount, StepLength, Swing,
    SwingGrid, Tempo, TickIndex, TrackIndex, Tuning,
};

use crate::{Digest, bits, random::Random};

const EDITS: u32 = 3000;
const BLOCKS: u32 = 400;
const HISTORY_CALLS: u32 = 1_600;

const STEP_LENGTHS: [StepLength; 4] = [
    StepLength::Quarter,
    StepLength::Sixteenth,
    StepLength::SixteenthTriplet,
    StepLength::ThirtySecondTriplet,
];
const INTERPOLATIONS: [Interpolation; 3] = [
    Interpolation::Hold,
    Interpolation::Linear,
    Interpolation::Smooth,
];
const TUNINGS: [BuiltInTuning; 5] = [
    BuiltInTuning::Rast,
    BuiltInTuning::Bayati,
    BuiltInTuning::Sikah,
    BuiltInTuning::Huzam,
    BuiltInTuning::Saba,
];

pub(super) fn half_word(random: &mut Random) -> u16 {
    let [low, high, ..] = random.word().to_le_bytes();
    u16::from_le_bytes([low, high])
}

pub(super) fn item<T: Copy, const N: usize>(random: &mut Random, items: [T; N]) -> T {
    let [.., last] = random.word().to_le_bytes();
    items[usize::from(last) % N]
}

pub(super) fn tempo(random: &mut Random) -> Option<Tempo> {
    Tempo::new(2_000 + half_word(random) % 28_001).ok()
}

/// Makes an edit from random numbers, or `None` when they form no valid one.
fn edit(random: &mut Random) -> Option<Edit> {
    let track = TrackIndex::new(random.below(4)).ok()?;
    let clip = ClipId::new(track, ClipIndex::new(random.below(4)).ok()?);
    let lane = LaneIndex::new(random.below(8)).ok()?;
    let step = ClipStep::new(random.below(64)).ok()?;
    Some(match random.below(128) {
        0 => Edit::Clear(clip),
        1..8 => {
            let steps = StepCount::new(random.below(65)).ok()?;
            let step_length = item(random, STEP_LENGTHS);
            let swing = item(random, [ClipSwing::Follows, ClipSwing::Ignores]);
            Edit::Settings(clip, ClipSettings::new(steps, step_length, swing))
        }
        8..12 => Edit::Lane(clip, lane, None),
        12..32 => {
            let parameter = ParameterIndex::new(random.below(16).into()).ok()?;
            let phantom_step = [
                PhantomStep::Wrap,
                PhantomStep::Hold,
                PhantomStep::Value(random.norm()),
            ];
            let phantom_step = item(random, phantom_step);
            let interpolation = item(random, INTERPOLATIONS);
            let settings = LaneSettings::new(parameter, interpolation, phantom_step);
            Edit::Lane(clip, lane, Some(settings))
        }
        32..80 => {
            let mut bytes = [step.number(), 0, 0, 0, 0, 0, 0, 0, 0, 100, 0, 1];
            let [length, pitch, micro_timing, level] = random.word().to_le_bytes();
            [bytes[1], bytes[3], bytes[5], bytes[6]] = [length, pitch, micro_timing, level];
            Edit::Note(clip, Note::from_bytes(bytes).ok()?)
        }
        80..90 => Edit::Value(clip, lane, step, None),
        _ => Edit::Value(clip, lane, step, Some(random.norm())),
    })
}

fn clips() -> impl Iterator<Item = ClipId> {
    TrackIndex::all().flat_map(|track| ClipIndex::all().map(move |clip| ClipId::new(track, clip)))
}

fn emit_song(song: &Song, emit: &mut dyn FnMut(u32)) {
    emit(song.free_note_chunks());
    emit(song.free_lane_pages());
    for (clip, tuning) in clips().zip(TUNINGS.into_iter().cycle()) {
        let tuning = Tuning::from(tuning);
        let clip = song.clip(clip);
        let mut digest = Digest::new();
        for note in clip.notes() {
            let bytes = note.to_bytes();
            let (words, _) = bytes.as_chunks::<4>();
            for word in words {
                digest.add(u32::from_le_bytes(*word));
            }
            if let (Pitch::Note(pitch), Ok(key)) = (note.pitch(), Key::new(bytes[0] % 12)) {
                let pitch = tuning.pitch(pitch, note.fine_offset(), key);
                digest.add(bits(pitch.semitones()));
            }
        }
        for lane in LaneIndex::all().filter_map(|lane| clip.lane(lane)) {
            for step in ClipStep::all() {
                digest.add(
                    lane.value(step)
                        .map_or(u32::MAX, |value| value.steps().into()),
                );
            }
        }
        emit(digest.value());
    }
}

#[inline(never)]
fn apply(song: &mut Song, history: &mut History, edit: &Edit) -> bool {
    history.apply(song, edit).is_ok()
}

#[inline(never)]
fn undo(song: &mut Song, history: &mut History) -> bool {
    history.undo(song, Other::value).is_some()
}

#[inline(never)]
fn redo(song: &mut Song, history: &mut History) -> bool {
    history.redo(song, Other::value).is_some()
}

/// Edits a song in steps, of which it takes some back and does some again. At
/// the end, it takes back all that the history holds.
fn run_history(song: &mut Song, history: &mut History, emit: &mut dyn FnMut(u32)) {
    let mut random = Random::new();
    let mut digest = Digest::new();
    for _ in 0..HISTORY_CALLS {
        let is_done = match random.below(16) {
            0..4 => {
                history.end_step(song);
                true
            }
            4..6 => undo(song, history),
            6 => redo(song, history),
            _ => edit(&mut random).is_some_and(|edit| apply(song, history, &edit)),
        };
        digest.add(is_done.into());
    }
    emit(digest.value());
    emit_song(song, emit);
    let mut count = 0;
    while undo(song, history) {
        count += 1;
    }
    emit(count);
    emit_song(song, emit);
}

/// Fills `song`, which is empty, with random edits, and follows its lanes at
/// changing tempos from before a quarter note on.
#[inline(never)]
pub(super) fn run(song: &mut Song, history: &mut History, emit: &mut dyn FnMut(u32)) {
    let mut random = Random::new();
    for _ in 0..EDITS / 100 {
        let mut digest = Digest::new();
        for _ in 0..100 {
            let result = edit(&mut random).map(|edit| song.apply(&edit).is_ok());
            digest.add(result.map_or(2, u32::from));
        }
        emit(digest.value());
    }
    emit_song(song, emit);
    run_history(song, history, emit);

    let mut clock = Clock::new(Tempo::MAX);
    let origin = SongTime::START.plus(black_box(2_640));
    let mut time = origin.minus(100);
    let mut swing = Swing::STRAIGHT;
    for block_number in 0..BLOCKS {
        if block_number % 8 == 0 {
            clock.set_tempo(tempo(&mut random).unwrap_or(Tempo::MAX));
            let grid = item(&mut random, [SwingGrid::Eighth, SwingGrid::Sixteenth]);
            swing = Swing::new(grid, 50 + random.below(26)).unwrap_or(Swing::STRAIGHT);
        }
        let mut digest = Digest::new();
        let block = clock.next_block();
        for pulse in 0..=block.pulses() {
            let frame = block.frame(pulse);
            digest.add(frame.map_or(u32::MAX, |frame| frame.number().into()));
        }
        for tick in TickIndex::all().map(|tick| block.tick(time, tick)) {
            digest.add(tick.position().quarter_notes());
            digest.add(tick.position().fraction());
            for clip in clips().map(|clip| song.clip(clip)) {
                for lane in LaneIndex::all().filter_map(|lane| clip.lane(lane)) {
                    if let Some(span) = lane.span(origin, swing, tick) {
                        let mut segment = span.segment(tick);
                        digest.add(bits(segment.value()));
                        segment.advance();
                        digest.add(bits(segment.value()));
                    }
                }
            }
        }
        time = time.plus(block.pulses());
        emit(digest.value());
    }
}
