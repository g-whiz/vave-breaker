use vave_mod::{
    Interpolation, LaneIndex, Modulator, ModulatorKind, Norm, PatchChange, Place, Scope, SlotIndex,
};
use vave_seq::{
    BLOCK_FRAMES, BuiltInTuning, Chance, ClipId, ClipIndex, ClipSettings, ClipStep, Command,
    Condition, Degree, Edit, Event, Frames, Key, LaneSettings, Launch, LaunchQuantization, Level,
    LiveNote, MELODIC_EFFECTS, MidiChannel, Mode, Note, NoteLength, NoteNumber, NoteSource,
    PassCycle, PhantomStep, Pitch, RepeatLevel, Repeats, STEPS_PER_PAGE, SceneIndex, Song, Status,
    StepCount, StepLength, Tempo, TickIndex, TrackIndex, Tuning, UserTuningIndex,
};

use super::{
    State,
    song::{half_word, item, tempo},
};
use crate::{Digest, bits, random::Random};

const RANDOM_BLOCKS: u32 = 600;
const ORDINARY_BLOCKS: u32 = 48;
const FULL_BLOCKS: u32 = 48;
const EDITED_BLOCKS: u32 = 48;
const REPEATED_BLOCKS: u32 = 48;
const DENSE_BLOCKS: u32 = 48;

/// The steps of the shortest clip whose lanes hold as many values as a page.
const EVERY_STEP: [u8; STEPS_PER_PAGE] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

/// The two clips of a track that together hold as much as the song allows.
const FULL_CLIPS: u8 = 2;

const MODES: [Mode; 4] = [Mode::Major, Mode::Saba, Mode::Blues, Mode::Chromatic];
const QUANTIZATIONS: [LaunchQuantization; 3] = [
    LaunchQuantization::Off,
    LaunchQuantization::Sixteenth,
    LaunchQuantization::Quarter,
];

#[inline(never)]
fn status(state: &State) -> Status {
    state.sequencer.status(&state.patches)
}

/// Splits the note of a clip that comes at `place`, on a later step.
#[inline(never)]
fn split(state: &mut State, clip: ClipId, place: usize, distance: u8) -> bool {
    let Some(note) = state.song.clip(clip).notes().nth(place) else {
        return false;
    };
    ClipStep::new(note.step().number() + distance).is_ok_and(|step| {
        state
            .song
            .apply(&Edit::Split(clip, step, note.pitch()))
            .is_ok()
    })
}

/// Returns when a message arrives that plays at `frame` of the next block.
fn arrival(state: &State, frame: u32) -> Frames {
    let length = u32::from(BLOCK_FRAMES);
    Frames::new((state.block_count * length).wrapping_sub(length) + frame)
}

/// Starts 32 live notes in the next block, in turn on all tracks.
fn play_chords(state: &mut State) {
    for number in 0..32 {
        let track = TrackIndex::new(number % 4);
        let pitch = NoteNumber::new(20 + 3 * number + (state.block_count % 2) as u8);
        if let (Ok(track), Ok(pitch), Ok(channel)) = (track, pitch, MidiChannel::new(1)) {
            let source = NoteSource::Midi(channel, pitch);
            let note = LiveNote::new(source, Pitch::Note(pitch), Level::FULL);
            let arrival = arrival(state, 4 * u32::from(number));
            let _is_full = state.sequencer.note_on(track, note, arrival).is_err();
        }
    }
}

/// Computes a block, passes its patch changes on, and returns the hash of its
/// events.
fn play_block(state: &mut State) -> u32 {
    state.next_block();
    state.block_count += 1;
    let mut digest = Digest::new();
    for (track, patch) in TrackIndex::all().zip(&mut state.patches) {
        for tick in TickIndex::all() {
            digest.add(state.output.position(tick).fraction());
            for event in state.output.events(track, tick) {
                add_event(&mut digest, event);
            }
        }
        for change in state.output.patch_changes(track) {
            digest.add(patch.apply(&change).is_ok().into());
        }
    }
    let status = status(state);
    for status in TrackIndex::all().map(|track| status.track(track)) {
        digest.add(status.pulses_until_launch().unwrap_or(u32::MAX));
        let degree = Degree::new(-9).ok().map(Pitch::Degree);
        let note = degree.and_then(|degree| status.note(degree));
        digest.add(note.map_or(u32::MAX, |note| note.number().into()));
        if let Some(position) = status.position() {
            digest.add(position.step().number().into());
            digest.add(position.progress().steps().into());
        }
    }
    digest.value()
}

fn add_event(digest: &mut Digest, event: Event) {
    match event {
        Event::Patch(PatchChange::Seed { project, .. }) => digest.add(project),
        Event::Patch(PatchChange::Lane(_, lane)) => {
            digest.add(lane.map_or(u32::MAX, |lane| lane.parameter().number().into()));
        }
        Event::Patch(_) => digest.add(0),
        Event::Jump(position) => digest.add(position.fraction()),
        Event::ClipStart(start) => {
            digest.add(start.frame().number().into());
            digest.add(start.origin().quarter_notes());
            digest.add(start.origin().fraction());
        }
        Event::Segment(lane, segment) => {
            digest.add(lane.number().into());
            if let Some(mut segment) = segment {
                digest.add(bits(segment.value()));
                segment.advance();
                digest.add(bits(segment.value()));
            }
        }
        Event::NoteEnd(end) => {
            digest.add(end.frame().number().into());
            digest.add(end.id().number().into());
        }
        Event::NoteStart(start) => {
            digest.add(start.frame().number().into());
            digest.add(start.id().number().into());
            digest.add(start.count());
            digest.add(start.number().number().into());
            digest.add(bits(start.pitch().semitones()));
            digest.add(start.level().number().into());
            if let Some(glide) = start.glide() {
                digest.add(bits(glide.from().semitones()));
                digest.add(glide.previous() as u32);
            }
        }
    }
}

/// Gives every track its note effects, modulators whose parameters lanes can
/// move, and a mode and a tuning of its own.
fn set_up_patches(state: &mut State) {
    let effects = PatchChange::Module(Place::NoteEffects, Some(&MELODIC_EFFECTS));
    let lfo = Some(Modulator::new(ModulatorKind::Lfo, Scope::Track));
    for (patch, entry) in state.patches.iter_mut().zip(0..) {
        let mut accept = |change| {
            let _is_accepted = patch.apply(&change).is_ok();
        };
        accept(effects);
        for slot in SlotIndex::all() {
            accept(PatchChange::Slot(slot, lfo));
        }
        for (number, choice, count) in [(1, 13 + entry, 19), (3, 1 + 2 * entry, 10)] {
            if let Some(parameter) = patch.parameter(Place::NoteEffects, number) {
                let value = Norm::for_choice(choice, count);
                let _is_accepted = patch.apply(&PatchChange::Base(parameter, value)).is_ok();
            }
        }
    }
    if let Ok(index) = UserTuningIndex::new(1) {
        let tuning = Tuning::from(BuiltInTuning::Saba);
        let _is_accepted = state.song.apply(&Edit::Tuning(index, tuning)).is_ok();
    }
}

/// Returns a parameter for each lane, by its place and its number: the rate of each
/// slot, and then its phase.
fn lane_targets() -> impl Iterator<Item = (Place, u8)> {
    [1, 3]
        .into_iter()
        .flat_map(|number| SlotIndex::all().map(move |slot| (Place::Slot(slot), number)))
}

/// Fills two clips of each track with all the notes and values of lanes that the
/// song has room for.
fn fill_song(state: &mut State, random: &mut Random) {
    for (place, track) in TrackIndex::all().enumerate() {
        for clip in ClipIndex::all().take(FULL_CLIPS.into()) {
            fill_clip(state, random, place, ClipId::new(track, clip));
        }
    }
}

fn fill_clip(state: &mut State, random: &mut Random, place: usize, clip: ClipId) {
    let mut edit = |edit| {
        let _is_accepted = state.song.apply(&edit).is_ok();
    };
    if let Ok(steps) = StepCount::new(64) {
        let length = StepLength::Sixteenth;
        edit(Edit::Settings(clip, ClipSettings::new(steps, length)));
    }
    for (lane, (slot, number)) in LaneIndex::all().zip(lane_targets()) {
        let Some(parameter) = state.patches[place].parameter(slot, number) else {
            continue;
        };
        let settings = LaneSettings::new(parameter, Interpolation::Smooth, PhantomStep::Wrap);
        edit(Edit::Lane(clip, lane, Some(settings)));
        for step in ClipStep::all().take(STEPS_PER_PAGE) {
            edit(Edit::Value(clip, lane, step, Some(random.norm())));
        }
    }
    let Ok(chance) = Chance::new(99) else {
        return;
    };
    for step in ClipStep::all().filter(|step| step.number() % 8 == 0) {
        let lowest = random.below(28).cast_signed() - 14;
        for note in 0..8 {
            let degree = Degree::new(lowest + note);
            if let (Ok(degree), Ok(length)) = (degree, NoteLength::new(900)) {
                let note = Note::new(step, length, Pitch::Degree(degree)).with_chance(chance);
                edit(Edit::Note(clip, note));
            }
        }
    }
}

fn condition(random: &mut Random) -> Condition {
    let cycle = PassCycle::new(1 + random.below(2), 2);
    let cycle = cycle.map_or(Condition::Always, Condition::Cycle);
    let conditions = [
        Condition::Always,
        Condition::Always,
        Condition::NotFirstPass,
        cycle,
        Condition::Fill,
        Condition::NotFill,
    ];
    item(random, conditions)
}

fn repeats(random: &mut Random) -> Option<Repeats> {
    let levels = [RepeatLevel::Stays, RepeatLevel::Falls, RepeatLevel::Rises];
    let level = item(random, levels);
    let count = 1 + random.below(8);
    Repeats::new(item(random, [1, count]), level).ok()
}

fn random_note(random: &mut Random) -> Option<Note> {
    let step = ClipStep::new(random.below(16)).ok()?;
    let length = NoteLength::new(1 + half_word(random) % 1_000).ok()?;
    let pitch = Pitch::Degree(Degree::new(random.below(32).cast_signed() - 16).ok()?);
    let chance = Chance::new(1 + random.below(100)).ok()?;
    let timing = random.below(255).wrapping_sub(127).cast_signed();
    Some(
        Note::new(step, length, pitch)
            .with_chance(chance)
            .with_condition(condition(random))
            .with_micro_timing(item(random, [0, timing]))
            .with_repeats(repeats(random)?),
    )
}

fn random_command(song: &Song, random: &mut Random) -> Option<Command> {
    let track = TrackIndex::new(random.below(4)).ok()?;
    Some(match random.below(32) {
        0 => Command::Start,
        1 => Command::Stop,
        2..6 => Command::Tempo(tempo(random)?),
        6 => Command::Mode(Key::new(random.below(12)).ok()?, item(random, MODES)),
        7 => Command::PressFill,
        8 => Command::ReleaseFill,
        9 | 10 => Command::Quantization(item(random, QUANTIZATIONS)),
        11 => Command::Launch(track, Launch::Stop),
        12..20 => {
            let clip = ClipIndex::new(random.below(4)).ok()?;
            Command::Launch(track, Launch::Start(clip))
        }
        20 => Command::CancelLaunch(track),
        21 => Command::CancelScene,
        22 | 23 => {
            let scene = SceneIndex::new(random.below(4)).ok()?;
            Command::Scene(scene, *song.scene(scene))
        }
        _ => return None,
    })
}

/// Plays random clips, commands, and live notes.
fn play_random(state: &mut State, random: &mut Random, emit: &mut dyn FnMut(u32)) {
    for _ in 0..400 {
        let track = TrackIndex::new(random.below(4));
        let clip = ClipIndex::new(random.below(4));
        if let (Ok(track), Ok(clip), Some(note)) = (track, clip, random_note(random)) {
            let note = Edit::Note(ClipId::new(track, clip), note);
            let _is_accepted = state.song.apply(&note).is_ok();
        }
    }
    let mut digest = Digest::new();
    for _ in 0..200 {
        let track = TrackIndex::new(random.below(4));
        let clip = ClipIndex::new(random.below(4));
        let (place, distance) = (random.below(32), 1 + random.below(4));
        if let (Ok(track), Ok(clip)) = (track, clip) {
            let clip = ClipId::new(track, clip);
            digest.add(split(state, clip, place.into(), distance).into());
        }
    }
    emit(digest.value());
    for scene in SceneIndex::all() {
        for track in TrackIndex::all() {
            let start = ClipIndex::new(random.below(4)).map_or(Launch::Keep, Launch::Start);
            let launch = item(random, [Launch::Keep, Launch::Stop, start, start]);
            let change = Edit::Launch(scene, track, launch);
            let _is_accepted = state.song.apply(&change).is_ok();
        }
        if let Ok(key) = Key::new(random.below(12)) {
            let mode = Some((key, item(random, MODES)));
            let change = Edit::SceneMode(scene, item(random, [None, mode]));
            let _is_accepted = state.song.apply(&change).is_ok();
        }
    }
    for track in TrackIndex::all() {
        if let Ok(clip) = ClipIndex::new(0) {
            let launch = Launch::Start(clip);
            state.sequencer.command(Command::Launch(track, launch));
        }
    }
    state.sequencer.command(Command::Start);
    for _ in 0..RANDOM_BLOCKS {
        if let Some(command) = random_command(&state.song, random) {
            state.sequencer.command(command);
        }
        for _ in 0..random.below(6) {
            play_live(state, random);
        }
        emit(play_block(state));
    }
}

/// Starts or ends a live note in the next block.
fn play_live(state: &mut State, random: &mut Random) {
    let arrival = arrival(state, random.below(128).into());
    let source = NoteSource::Key(random.below(24));
    let track = TrackIndex::new(random.below(4));
    let number = NoteNumber::new(40 + random.below(48));
    let is_taken = match (track, number) {
        (Ok(track), Ok(number)) if random.below(2) == 0 => {
            let note = LiveNote::new(source, Pitch::Note(number), Level::FULL);
            state.sequencer.note_on(track, note, arrival)
        }
        _ => state.sequencer.note_off(source, arrival),
    };
    let _is_full = is_taken.is_err();
}

/// Plays clips that fill the song, first without and then with a clip change on
/// every track, live notes, and a new tempo in each block.
fn play_full(state: &mut State, random: &mut Random, emit: &mut dyn FnMut(u32)) {
    fill_song(state, random);
    let start = |state: &mut State, clip: u8| {
        for track in TrackIndex::all() {
            if let Ok(clip) = ClipIndex::new(clip) {
                let launch = Launch::Start(clip);
                state.sequencer.command(Command::Launch(track, launch));
            }
        }
    };
    if let Ok(tempo) = Tempo::new(12_000) {
        state.sequencer.command(Command::Tempo(tempo));
    }
    start(state, 0);
    state.sequencer.command(Command::Start);
    for _ in 0..ORDINARY_BLOCKS {
        emit(play_block(state));
    }

    let quantization = Command::Quantization(LaunchQuantization::Off);
    state.sequencer.command(quantization);
    for block in 0..FULL_BLOCKS {
        let hundredths = if block % 2 == 0 { 30_000 } else { 29_999 };
        if let Ok(tempo) = Tempo::new(hundredths) {
            state.sequencer.command(Command::Tempo(tempo));
        }
        start(state, u8::from(block % 2 == 0));
        play_chords(state);
        emit(play_block(state));
    }
}

/// Plays a clip with 8 notes on each of its first steps on every track. In each
/// block, the tempo and a lane of every clip change, and 32 live notes
/// start.
fn play_edited(
    state: &mut State,
    step_length: StepLength,
    keyframes: &[u8],
    emit: &mut dyn FnMut(u32),
) {
    state.reset();
    set_up_patches(state);
    let Some(steps) = keyframes
        .last()
        .and_then(|last| StepCount::new(last + 1).ok())
    else {
        return;
    };
    for track in TrackIndex::all() {
        let Ok(clip) = ClipIndex::new(0) else {
            return;
        };
        fill_edited_clip(
            state,
            ClipId::new(track, clip),
            step_length,
            steps,
            keyframes,
        );
        let launch = Command::Launch(track, Launch::Start(clip));
        state.sequencer.command(launch);
    }
    state.sequencer.command(Command::Start);
    for block in 0..EDITED_BLOCKS {
        change_everything(state, block % 2 == 0);
        play_chords(state);
        emit(play_block(state));
    }
}

/// Changes the tempo and a lane of the first clip of every track, in an
/// even block to other values than in an odd one.
fn change_everything(state: &mut State, is_even: bool) {
    if let Ok(tempo) = Tempo::new(if is_even { 30_000 } else { 29_999 }) {
        state.sequencer.command(Command::Tempo(tempo));
    }
    for (place, track) in TrackIndex::all().enumerate() {
        let slot = SlotIndex::all().last().map(Place::Slot);
        let parameter =
            slot.and_then(|slot| state.patches[place].parameter(slot, if is_even { 3 } else { 4 }));
        if let (Ok(clip), Some(parameter), Some(lane)) =
            (ClipIndex::new(0), parameter, LaneIndex::all().last())
        {
            let settings = LaneSettings::new(parameter, Interpolation::Smooth, PhantomStep::Wrap);
            let change = Edit::Lane(ClipId::new(track, clip), lane, Some(settings));
            let _is_accepted = state.song.apply(&change).is_ok();
        }
    }
}

fn fill_edited_clip(
    state: &mut State,
    clip: ClipId,
    step_length: StepLength,
    steps: StepCount,
    keyframes: &[u8],
) {
    let settings = ClipSettings::new(steps, step_length);
    fill_lanes(state, clip, settings, keyframes);
    let (Ok(chance), Ok(length)) = (Chance::new(99), NoteLength::new(61_440)) else {
        return;
    };
    for step in ClipStep::all().take(16) {
        for note in 0..8 {
            if let Ok(number) = NoteNumber::new(30 + 6 * note + step.number() % 2) {
                let note = Note::new(step, length, Pitch::Note(number)).with_chance(chance);
                let _is_accepted = state.song.apply(&Edit::Note(clip, note)).is_ok();
            }
        }
    }
}

/// Gives a clip its settings and a lane for each of 8 parameters.
fn fill_lanes(state: &mut State, clip: ClipId, settings: ClipSettings, keyframes: &[u8]) {
    let mut edit = |edit| {
        let _is_accepted = state.song.apply(&edit).is_ok();
    };
    edit(Edit::Settings(clip, settings));
    let patch = &state.patches[usize::from(clip.track().number())];
    for (lane, (slot, number)) in LaneIndex::all().zip(lane_targets()) {
        let Some(parameter) = patch.parameter(slot, number) else {
            continue;
        };
        let settings = LaneSettings::new(parameter, Interpolation::Smooth, PhantomStep::Wrap);
        edit(Edit::Lane(clip, lane, Some(settings)));
        for step in keyframes
            .iter()
            .filter_map(|step| ClipStep::new(*step).ok())
        {
            let value = Norm::for_choice(step.number() % 5, 5);
            edit(Edit::Value(clip, lane, step, Some(value)));
        }
    }
}

/// Plays a clip on every track whose notes all have times of their own and repeat
/// on almost every pulse, with 32 live notes in every second block.
fn play_repeats(state: &mut State, emit: &mut dyn FnMut(u32)) {
    state.reset();
    set_up_patches(state);
    let Ok(clip) = ClipIndex::new(0) else {
        return;
    };
    for track in TrackIndex::all() {
        fill_repeated_clip(state, ClipId::new(track, clip));
        let launch = Command::Launch(track, Launch::Start(clip));
        state.sequencer.command(launch);
    }
    state.sequencer.command(Command::Tempo(Tempo::MAX));
    state.sequencer.command(Command::Start);
    for block in 0..REPEATED_BLOCKS {
        if block % 2 == 0 {
            play_chords(state);
        }
        emit(play_block(state));
    }
}

fn fill_repeated_clip(state: &mut State, clip: ClipId) {
    let mut edit = |edit| {
        let _is_accepted = state.song.apply(&edit).is_ok();
    };
    let (Ok(steps), Ok(length), Ok(repeats)) = (
        StepCount::new(16),
        NoteLength::new(24),
        Repeats::new(8, RepeatLevel::Falls),
    ) else {
        return;
    };
    let step_length = StepLength::ThirtySecondTriplet;
    let settings = ClipSettings::new(steps, step_length);
    edit(Edit::Settings(clip, settings));
    for step in ClipStep::all().take(16) {
        for note in 0..8_u8 {
            if let Ok(number) = NoteNumber::new(30 + 6 * note + step.number() % 2) {
                let timing = (4 * note).cast_signed();
                let note = Note::new(step, length, Pitch::Note(number))
                    .with_micro_timing(timing)
                    .with_repeats(repeats);
                edit(Edit::Note(clip, note));
            }
        }
    }
}

/// What happens in a song of [`play_dense`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dense {
    /// The notes repeat 8 times.
    Repeats,
    /// The notes repeat, and in each block the tempo and a lane of every clip
    /// change.
    EditedRepeats,
    /// The notes do not repeat, and the same things change.
    Edited,
    /// The notes repeat, and the same things change. The notes of a step share a pulse,
    /// just before that of the next step, and are degrees of a mode.
    EditedChords,
    /// The notes repeat, and the same things change. The notes of a step share two
    /// pulses, just before those of the next step, and lie outside the mode, which
    /// lanes choose on every step together with the key and the tuning. They play in
    /// every second pass.
    EditedEffects,
}

/// Plays a clip on every track in which the late notes of a step come just before
/// the early ones of the next step, with 32 live notes in each block.
fn play_dense(state: &mut State, dense: Dense, emit: &mut dyn FnMut(u32)) {
    state.reset();
    set_up_patches(state);
    let Ok(clip) = ClipIndex::new(0) else {
        return;
    };
    for track in TrackIndex::all() {
        fill_dense_clip(state, ClipId::new(track, clip), dense);
        let launch = Command::Launch(track, Launch::Start(clip));
        state.sequencer.command(launch);
    }
    state.sequencer.command(Command::Tempo(Tempo::MAX));
    state.sequencer.command(Command::Start);
    for block in 0..DENSE_BLOCKS {
        if dense != Dense::Repeats {
            change_everything(state, block % 2 == 0);
        }
        play_chords(state);
        emit(play_block(state));
    }
}

fn fill_dense_clip(state: &mut State, clip: ClipId, dense: Dense) {
    let has_effects = dense == Dense::EditedEffects;
    let (steps, length) = match dense {
        Dense::EditedChords => (15, 8),
        Dense::EditedEffects => (16, 9),
        Dense::Repeats | Dense::EditedRepeats | Dense::Edited => (16, 14),
    };
    let count = if dense == Dense::Edited { 1 } else { 8 };
    let level = if has_effects {
        RepeatLevel::Rises
    } else {
        RepeatLevel::Falls
    };
    let (Ok(steps), Ok(chance), Ok(length), Ok(repeats)) = (
        StepCount::new(steps),
        Chance::new(99),
        NoteLength::new(length),
        Repeats::new(count, level),
    ) else {
        return;
    };
    let step_length = StepLength::ThirtySecondTriplet;
    let settings = ClipSettings::new(steps, step_length);
    fill_lanes(state, clip, settings, &EVERY_STEP);
    let mut condition = Condition::Always;
    if has_effects {
        fill_effect_lanes(state, clip);
        condition = PassCycle::new(1, 2).map_or(condition, Condition::Cycle);
    }
    for step in ClipStep::all().take(steps.number().into()) {
        for note in 0..8_u8 {
            let is_odd = step.number() % 2 == 1;
            let (pitch, timing) = dense_place(dense, note, is_odd);
            if let Some(pitch) = pitch {
                let note = Note::new(step, length, pitch)
                    .with_chance(chance)
                    .with_condition(condition)
                    .with_micro_timing(timing)
                    .with_repeats(repeats);
                let _is_accepted = state.song.apply(&Edit::Note(clip, note)).is_ok();
            }
        }
    }
}

/// Returns the pitch and the micro-timing of a note of a dense clip, of which the even
/// steps have late notes and the odd ones early notes.
fn dense_place(dense: Dense, note: u8, is_odd: bool) -> (Option<Pitch>, i8) {
    let odd = u8::from(is_odd);
    let fixed = |number| NoteNumber::new(number).map(Pitch::Note).ok();
    match dense {
        Dense::EditedChords => {
            let number = (7 * note + odd).cast_signed() - 30;
            let pitch = Degree::new(number).map(Pitch::Degree).ok();
            (pitch, if is_odd { i8::MIN } else { i8::MAX })
        }
        Dense::EditedEffects => {
            let apart = if note < 4 { 0 } else { 3 };
            let timing = if is_odd {
                i8::MIN + apart
            } else {
                i8::MAX - apart
            };
            (fixed(122 - 7 * note - odd), timing)
        }
        Dense::Repeats | Dense::EditedRepeats | Dense::Edited => {
            let first = if is_odd { -127 } else { 100 };
            (fixed(30 + 6 * note + odd), first + 3 * note.cast_signed())
        }
    }
}

/// Moves the first four lanes of a clip to the key, the mode, the rule for notes
/// outside it, and the tuning.
fn fill_effect_lanes(state: &mut State, clip: ClipId) {
    let patch = &state.patches[usize::from(clip.track().number())];
    for (lane, number) in LaneIndex::all().zip(0..4) {
        let Some(parameter) = patch.parameter(Place::NoteEffects, number) else {
            continue;
        };
        let settings = LaneSettings::new(parameter, Interpolation::Smooth, PhantomStep::Wrap);
        let edit = Edit::Lane(clip, lane, Some(settings));
        let _is_accepted = state.song.apply(&edit).is_ok();
        for step in ClipStep::all().take(STEPS_PER_PAGE) {
            let value = match number {
                0 => Norm::for_choice(1 + step.number() % 12, 13),
                1 => Norm::for_choice(16, 19),
                2 => Norm::for_choice(0, 3),
                _ => Norm::for_choice(1 + step.number() % 9, 10),
            };
            let edit = Edit::Value(clip, lane, step, Some(value));
            let _is_accepted = state.song.apply(&edit).is_ok();
        }
    }
}

/// Plays all songs, of which `state` holds none yet.
#[inline(never)]
pub(crate) fn run(state: &mut State, emit: &mut dyn FnMut(u32)) {
    let mut random = Random::new();
    set_up_patches(state);
    play_random(state, &mut random, emit);
    state.reset_song();
    play_full(state, &mut random, emit);
    play_edited(state, StepLength::Sixteenth, &[0, 63], emit);
    play_edited(state, StepLength::ThirtySecondTriplet, &EVERY_STEP, emit);
    play_repeats(state, emit);
    for dense in [
        Dense::Repeats,
        Dense::EditedRepeats,
        Dense::Edited,
        Dense::EditedChords,
        Dense::EditedEffects,
    ] {
        play_dense(state, dense, emit);
    }
}
