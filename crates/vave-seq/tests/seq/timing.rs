use std::collections::{HashMap, HashSet};

use vave_mod::{Interpolation, Norm, hash};
use vave_seq::{
    BLOCK_FRAMES, Balance, Chance, ClipId, ClipSettings, ClipStep, ClipSwing, Command, Condition,
    Degree, Edit, FineOffset, Key, LaneSettings, LaunchQuantization, Level, Mode, Note, NoteLength,
    NoteNumber, NoteSource, PassCycle, PhantomStep, Pitch, PreviousNote, RepeatLevel, Repeats,
    SceneIndex, StepCount, StepLength, Swing, SwingGrid, Tempo,
};

use crate::{
    random::Random,
    stage::{Played, Stage, clip, note, track},
};

const STEP_LENGTHS: [StepLength; 7] = [
    StepLength::Quarter,
    StepLength::Eighth,
    StepLength::EighthTriplet,
    StepLength::Sixteenth,
    StepLength::SixteenthTriplet,
    StepLength::ThirtySecond,
    StepLength::ThirtySecondTriplet,
];
const LEVELS: [RepeatLevel; 3] = [RepeatLevel::Stays, RepeatLevel::Falls, RepeatLevel::Rises];

/// A pulse that lies behind the end of every test.
const NEVER: i64 = i64::MAX;

/// The rhythm of a clip in a project, as the model reads it.
#[derive(Clone, Copy, Debug)]
struct Rhythm {
    steps: u8,
    step_length: StepLength,
    is_swung: bool,
    /// The grid of the swing in pulses, and the share of its first half.
    swing: (i64, u8),
}

impl Rhythm {
    fn random(random: &mut Random, swing: (i64, u8)) -> Self {
        Self {
            steps: 1 + random.byte_below(16),
            step_length: random.item(&STEP_LENGTHS),
            is_swung: random.below(4) > 0,
            swing,
        }
    }

    fn settings(self) -> ClipSettings {
        let swing = if self.is_swung {
            ClipSwing::Follows
        } else {
            ClipSwing::Ignores
        };
        ClipSettings::new(StepCount::new(self.steps).unwrap(), self.step_length, swing)
    }

    fn pulses(self) -> i64 {
        i64::from(self.steps) * i64::from(self.step_length.pulses())
    }

    /// Returns the pulse at which something at `time` without swing happens.
    fn swung(self, time: i64) -> i64 {
        let (grid, share) = self.swing;
        if !self.is_swung {
            return time;
        }
        let middle = (2 * grid * i64::from(share) + 50) / 100;
        let (pair, place) = (time.div_euclid(2 * grid), time.rem_euclid(2 * grid));
        let place = if place < grid {
            place * middle / grid
        } else {
            middle + (place - grid) * (2 * grid - middle) / grid
        };
        2 * grid * pair + place
    }
}

/// The part of a clip that plays, from its launch until another one.
#[derive(Clone, Copy, Debug)]
struct Run<'a> {
    rhythm: Rhythm,
    notes: &'a [Note],
    clip: u8,
    origin: i64,
    end: i64,
    /// The first pulse after the launch at `launch` was given, and after it was
    /// taken back.
    wait: Option<(i64, i64)>,
    launch: i64,
}

/// A repeat of a note, or a note that plays once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Sound {
    start: i64,
    number: u8,
    end: i64,
    level: u8,
    count: u32,
}

/// Returns the number of a note, by which the model tells the notes apart.
fn number(note: Note) -> u8 {
    match note.pitch() {
        Pitch::Note(number) => number.number(),
        Pitch::Degree(degree) => panic!("the model has no place for {degree:?}"),
    }
}

fn is_chosen(note: Note, word: u32, pass: i64) -> bool {
    let is_met = match note.condition() {
        Condition::Always | Condition::NotFill => true,
        Condition::FirstPass => pass == 0,
        Condition::NotFirstPass => pass > 0,
        Condition::Cycle(cycle) => pass % i64::from(cycle.passes()) + 1 == i64::from(cycle.pass()),
        Condition::Fill => false,
    };
    let pass = u32::try_from(pass).unwrap();
    let percent = f64::from(hash(0, &[1, 0, word, pass]) >> 16) / 655.36;
    is_met && percent < f64::from(note.chance().number())
}

/// Returns the repeats of each note that plays before the pulse `until`, one list
/// for each time that a note plays.
fn sounds(run: &Run<'_>, until: i64) -> Vec<Vec<Sound>> {
    let rhythm = run.rhythm;
    let step_length = f64::from(rhythm.step_length.pulses());
    let mut all = Vec::new();
    for pass in 0..=(until - run.origin) / rhythm.pulses() + 1 {
        for note in run.notes {
            if note.step().number() >= rhythm.steps {
                continue;
            }
            let word = u32::from(run.clip)
                | u32::from(note.step().number()) << 8
                | u32::from(number(*note)) << 16;
            if !is_chosen(*note, word, pass) {
                continue;
            }
            let step = run.origin
                + pass * rhythm.pulses()
                + i64::from(note.step().number()) * i64::from(rhythm.step_length.pulses());
            let shift = (f64::from(note.micro_timing()) * step_length / 256.0).floor();
            #[expect(clippy::cast_possible_truncation, reason = "a shift is below a step")]
            let time = step + shift as i64;
            let own = rhythm.swung(time);
            let mut start = own.max(run.origin);
            if let Some((given, taken_back)) = run.wait
                && start >= given
                && start < taken_back
                && rhythm.swung(step) >= run.launch
            {
                start = taken_back;
            }
            if start >= run.end.min(until) {
                continue;
            }
            let length = i64::from(note.length().number()).min(rhythm.pulses());
            let count = i64::from(note.repeats().count());
            let end = start + (rhythm.swung(time + length) - own).max(1);
            let first_count = hash(2, &[word, u32::try_from(pass).unwrap()]);
            let mut repeats: Vec<Sound> = Vec::new();
            for index in 0..count {
                let share = match note.repeats().level() {
                    RepeatLevel::Stays => count,
                    RepeatLevel::Falls => count - index,
                    RepeatLevel::Rises => index + 1,
                };
                let level = i64::from(note.level().number()) * 2 * share + count;
                let start = start + rhythm.swung(time + index * length / count) - own;
                let is_apart = repeats.last().is_none_or(|last| last.start < start);
                if !is_apart || (index > 0 && start >= end) {
                    continue;
                }
                repeats.push(Sound {
                    start,
                    number: number(*note),
                    end,
                    level: u8::try_from(level / (2 * count)).unwrap(),
                    count: if index == 0 {
                        first_count
                    } else {
                        hash(first_count, &[u32::try_from(index).unwrap()])
                    },
                });
            }
            all.push(repeats);
        }
    }
    all
}

/// Lets each note end where the next one with its number starts, and where its
/// clip ends, and returns every sound before the pulse `until`.
///
/// Of two notes on one pulse, the one of the later step counts, and the runs list
/// their notes in the order of the steps.
fn mix(runs: &[Run<'_>], until: i64) -> Vec<Sound> {
    let mut by_number: HashMap<u8, Vec<(i64, Vec<Sound>)>> = HashMap::new();
    for run in runs {
        for repeats in sounds(run, until) {
            let notes = by_number.entry(repeats[0].number).or_default();
            notes.push((run.end, repeats));
        }
    }
    let mut mixed = Vec::new();
    for notes in by_number.values_mut() {
        notes.sort_by_key(|(_, repeats)| repeats[0].start);
        let starts = notes.iter().map(|(_, repeats)| repeats[0].start).skip(1);
        let next: Vec<i64> = starts.chain([NEVER]).collect();
        for ((clip_end, repeats), next) in notes.iter().zip(next) {
            let limit = next.min(*clip_end);
            for (index, sound) in repeats.iter().enumerate() {
                let end = repeats.get(index + 1).map_or(sound.end, |next| next.start);
                let end = end.min(limit);
                if sound.start < limit && sound.start < until {
                    mixed.push(Sound { end, ..*sound });
                }
            }
        }
    }
    mixed.sort_unstable();
    mixed
}

/// Returns the first frame at or after a pulse at `tempo`.
fn frame(pulse: i64, tempo: Tempo) -> i64 {
    let units = pulse * 4_687_500;
    let per_frame = 17 * i64::from(tempo.hundredths());
    (units + per_frame - 1) / per_frame
}

/// Returns the first pulse that has not played when `blocks` blocks have.
fn next_pulse(blocks: u32, tempo: Tempo) -> i64 {
    let frames = i64::from(blocks) * i64::from(BLOCK_FRAMES);
    let is_later = |pulse: &i64| frame(*pulse, tempo) >= frames;
    (0..=frames).find(is_later).unwrap()
}

/// Returns the sounds of a track with frames in place of pulses. A sound that goes
/// on ends at frame [`NEVER`].
fn heard(played: &Played) -> Vec<Sound> {
    let mut ends = HashMap::new();
    for (frame, end) in &played.ends {
        ends.insert(end.id(), i64::from(*frame));
    }
    let mut heard: Vec<Sound> = played
        .starts
        .iter()
        .map(|(frame, start)| Sound {
            start: i64::from(*frame),
            number: start.number().number(),
            end: ends.get(&start.id()).copied().unwrap_or(NEVER),
            level: start.level().number(),
            count: start.count(),
        })
        .collect();
    heard.sort_unstable();
    heard
}

/// Compares what a track has played in `blocks` blocks with the model.
fn assert_plays(played: &Played, runs: &[Run<'_>], blocks: u32, tempo: Tempo, name: &str) {
    let frames = i64::from(blocks) * i64::from(BLOCK_FRAMES);
    let mut expected: Vec<Sound> = mix(runs, next_pulse(blocks, tempo))
        .into_iter()
        .map(|sound| {
            let end = frame(sound.end.min(NEVER / 8_000_000), tempo);
            Sound {
                start: frame(sound.start, tempo),
                end: if end < frames { end } else { NEVER },
                ..sound
            }
        })
        .collect();
    expected.sort_unstable();
    let heard = heard(played);
    for (heard, expected) in heard.iter().zip(&expected) {
        assert_eq!(heard, expected, "{name}");
    }
    assert_eq!(heard.len(), expected.len(), "{name}");
}

fn random_notes(random: &mut Random, steps: u8, lowest: u8) -> Vec<Note> {
    let mut notes: Vec<Note> = Vec::new();
    for _ in 0..=random.below(14) {
        let (step, place) = (random.byte_below(usize::from(steps)), random.byte_below(5));
        let length = match random.below(4) {
            0 => 1 + random.below(12),
            1 => 61_440,
            _ => 1 + random.below(2_000),
        };
        let conditions = [
            Condition::Always,
            Condition::FirstPass,
            Condition::NotFirstPass,
            Condition::NotFill,
            Condition::Cycle(PassCycle::new(2, 3).unwrap()),
        ];
        let timings = [
            0,
            i8::MIN,
            i8::MAX,
            random.word().to_le_bytes()[0].cast_signed(),
        ];
        let count = 1 + random.byte_below(8);
        let repeats = Repeats::new(count, random.item(&LEVELS)).unwrap();
        let note = Note::new(
            ClipStep::new(step).unwrap(),
            NoteLength::new(u16::try_from(length).unwrap()).unwrap(),
            Pitch::Note(NoteNumber::new(lowest + place).unwrap()),
        )
        .with_level(Level::new(random.byte_below(129)).unwrap())
        .with_chance(Chance::new(random.item(&[100, 60])).unwrap())
        .with_condition(random.item(&conditions))
        .with_micro_timing(random.item(&timings))
        .with_repeats(random.item(&[Repeats::ONCE, repeats]));
        let is_taken = |other: &Note| (other.step(), other.pitch()) == (note.step(), note.pitch());
        if !notes.iter().any(is_taken) {
            notes.push(note);
        }
    }
    notes.sort_by_key(|note| note.step());
    notes
}

/// Plays a random clip, a launch of another one, and perhaps the command that takes
/// it back. Returns whether every note had room in its block.
fn run(seed: u32) -> bool {
    let mut random = Random::new(seed.wrapping_mul(0x9e37_79b9));
    let mut stage = Stage::new();
    let tempo = random.tempo();
    let (grid, pulses) = random.item(&[(SwingGrid::Eighth, 480), (SwingGrid::Sixteenth, 240)]);
    let share = random.item(&[50, 75, 50 + random.clone().byte_below(26)]);
    let swing = Swing::new(grid, share).unwrap();
    let mut content = Vec::new();
    for place in 0..2 {
        let rhythm = Rhythm::random(&mut random, (pulses, share));
        let notes = random_notes(&mut random, rhythm.steps, 40 + 3 * place);
        let id = ClipId::new(track(0), clip(place));
        stage.edit(Edit::Settings(id, rhythm.settings()));
        stage.add_notes(0, place, notes.iter().copied());
        content.push((rhythm, notes));
    }
    stage.sequencer.command(Command::Tempo(tempo));
    stage.sequencer.command(Command::Swing(swing));
    let (quantization, multiple) = random.item(&[
        (LaunchQuantization::Off, 1),
        (LaunchQuantization::Sixteenth, 240),
        (LaunchQuantization::Quarter, 960),
    ]);
    stage.sequencer.command(Command::Quantization(quantization));
    stage.play(1);

    let given = 1 + random.below(1_500);
    let mut played = Played::default();
    let mut play = |stage: &mut Stage, count: u32| {
        let [track, ..] = stage.blocks(count);
        played.starts.extend(track.starts);
        played.ends.extend(track.ends);
    };
    play(&mut stage, given);
    stage.launch(0, 1);
    let now = next_pulse(given, tempo);
    let launch = (now + multiple - 1) / multiple * multiple;
    let mut taken_back = None;
    let blocks = given + 1_000;
    if random.below(2) == 0 {
        let wait = random.below(30);
        let time = next_pulse(given + wait, tempo);
        if time <= launch {
            play(&mut stage, wait);
            stage.sequencer.command(Command::CancelLaunch(track(0)));
            play(&mut stage, 1_000 - wait);
            taken_back = Some(time);
        } else {
            play(&mut stage, 1_000);
        }
    } else {
        play(&mut stage, 1_000);
    }

    let runs: Vec<Run<'_>> = content
        .iter()
        .zip(0..)
        .map(|((rhythm, notes), clip)| Run {
            rhythm: *rhythm,
            notes,
            clip,
            origin: if clip == 0 { 0 } else { launch },
            end: if clip == 0 && taken_back.is_none() {
                launch
            } else {
                NEVER
            },
            wait: (clip == 0).then_some((now, taken_back.unwrap_or(NEVER))),
            launch,
        })
        .collect();
    let has_room = stage.sequencer.refused_starts(track(0)) == 0;
    if has_room {
        let runs = if taken_back.is_some() {
            &runs[..1]
        } else {
            &runs
        };
        assert_plays(&played, runs, blocks, tempo, &format!("seed {seed}"));
    }
    has_room
}

fn run_all(seeds: u32) {
    let compared = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|first| {
                let seeds = (first..seeds).step_by(4);
                scope.spawn(move || seeds.filter(|seed| run(*seed)).count())
            })
            .collect();
        let counts = threads.into_iter().map(|thread| thread.join().unwrap());
        counts.sum::<usize>()
    });
    assert!(
        compared * 10 > usize::try_from(seeds).unwrap() * 9,
        "{compared}"
    );
}

#[test]
fn notes_and_repeats_play_as_in_a_simple_model() {
    run_all(400);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn many_notes_and_repeats_play_as_in_a_simple_model() {
    run_all(40_000);
}

/// Returns the notes that play from the pulse `from` on and before `until`, if no
/// note plays whose time without swing lies before `first`, each with its pulse.
fn notes_between(run: &Run<'_>, first: i64, (from, until): (i64, i64)) -> Vec<(i64, u8)> {
    let step_length = i64::from(run.rhythm.step_length.pulses());
    let mut played = Vec::new();
    for step in 0..60 {
        let place = step % i64::from(run.rhythm.steps);
        for note in run.notes {
            let shift = i64::from(note.micro_timing()) * step_length;
            let time = run.origin + step * step_length + shift.div_euclid(256);
            let pulse = run.rhythm.swung(time).max(run.origin);
            let is_heard = time >= first && (from..until).contains(&pulse);
            if i64::from(note.step().number()) == place && is_heard {
                played.push((pulse, step, number(*note)));
            }
        }
    }
    played.sort_unstable();
    let played = played.into_iter();
    played.map(|(pulse, _, number)| (pulse, number)).collect()
}

/// Changes the length of the steps and the swing once, soon after a launch inside a
/// swung pair, and checks that the clip goes on in the new grid.
fn change_grid(seed: u32) {
    let mut random = Random::new(seed.wrapping_mul(0x9e37_79b9));
    let mut stage = Stage::new();
    let swing = |random: &mut Random| {
        let (grid, pulses) = random.item(&[(SwingGrid::Eighth, 480), (SwingGrid::Sixteenth, 240)]);
        let share = random.item(&[50, 66, 75]);
        let command = Command::Swing(Swing::new(grid, share).unwrap());
        (command, (pulses, share))
    };
    let (command, old_swing) = swing(&mut random);
    let old = Rhythm::random(&mut random, old_swing);
    let notes: Vec<Note> = (0..old.steps)
        .map(|step| {
            let timing = random.word().to_le_bytes()[0].cast_signed();
            note(step, 1, 40 + step).with_micro_timing(random.item(&[0, i8::MIN, timing]))
        })
        .collect();
    let id = ClipId::new(track(0), clip(0));
    stage.edit(Edit::Settings(id, old.settings()));
    stage.add_notes(0, 0, notes.iter().copied());
    let tempo = Tempo::new(12_000).unwrap();
    let off = Command::Quantization(LaunchQuantization::Off);
    for command in [command, Command::Tempo(tempo), off, Command::Start] {
        stage.sequencer.command(command);
    }

    let launched = 1 + random.below(300);
    stage.blocks(launched);
    let origin = next_pulse(launched, tempo);
    stage.launch(0, 0);
    let changed = launched + 1 + random.below(60);
    let [before, ..] = stage.blocks(changed - launched);
    let (command, new_swing) = if random.below(2) == 0 {
        swing(&mut random)
    } else {
        (command, old_swing)
    };
    let mut new = Rhythm::random(&mut random, new_swing);
    new.steps = old.steps;
    while new.step_length == old.step_length {
        new.step_length = random.item(&STEP_LENGTHS);
    }
    stage.sequencer.command(command);
    stage.edit(Edit::Settings(id, new.settings()));
    let [after, ..] = stage.blocks(150);

    let now = next_pulse(changed, tempo);
    let until = next_pulse(changed + 150, tempo);
    let run = |rhythm| Run {
        rhythm,
        notes: &notes,
        clip: 0,
        origin,
        end: NEVER,
        wait: None,
        launch: NEVER,
    };
    let frames = |notes: Vec<(i64, u8)>| -> Vec<(u32, i32)> {
        let notes = notes.into_iter();
        notes
            .map(|(pulse, number)| (frame_of(pulse), i32::from(number)))
            .collect()
    };
    let expected = notes_between(&run(old), i64::MIN, (origin, now));
    assert_eq!(before.notes(), frames(expected), "seed {seed}");
    let has_passed = |rhythm: Rhythm, time: &i64| rhythm.swung(*time) >= now;
    let first = |rhythm| {
        let mut times = now - 1_000..=now;
        times.find(|time| has_passed(rhythm, time)).unwrap()
    };
    let first = first(old).max(first(new));
    let expected = notes_between(&run(new), first, (now, until));
    assert_eq!(after.notes(), frames(expected), "seed {seed}");
}

#[test]
fn a_new_step_length_goes_on_with_the_notes_that_have_not_passed() {
    (0..400).for_each(change_grid);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn many_new_step_lengths_go_on_with_the_notes_that_have_not_passed() {
    (0..60_000).for_each(change_grid);
}

#[test]
fn an_early_note_on_the_first_step_plays_after_a_change_to_longer_steps() {
    let id = ClipId::new(track(0), clip(0));
    let settings =
        |length| ClipSettings::new(StepCount::new(16).unwrap(), length, ClipSwing::Follows);
    let swing = |share| Command::Swing(Swing::new(SwingGrid::Eighth, share).unwrap());
    let mut stage = Stage::new();
    stage.edit(Edit::Settings(
        id,
        settings(StepLength::ThirtySecondTriplet),
    ));
    stage.add_notes(0, 0, [note(0, 1, 60).with_micro_timing(-32)]);
    let off = Command::Quantization(LaunchQuantization::Off);
    for command in [swing(75), off, Command::Start] {
        stage.sequencer.command(command);
    }
    let launched = blocks_until(440);
    stage.blocks(launched);
    let origin = next_pulse(launched, Tempo::new(12_000).unwrap());
    stage.launch(0, 0);
    let [before, ..] = stage.block();
    assert_eq!(before.numbers(), []);

    stage.edit(Edit::Settings(id, settings(StepLength::Quarter)));
    let [after, ..] = stage.blocks(200);
    let time = (origin - 120) * 3 / 2;
    assert_eq!(after.notes(), [(frame_of(time), 60)]);
}

/// Returns the first frame at or after a pulse at 120 BPM.
fn frame_of(pulse: i64) -> u32 {
    u32::try_from(frame(pulse, Tempo::new(12_000).unwrap())).unwrap()
}

/// Returns the number of blocks after which every pulse before `pulse` has played.
fn blocks_until(pulse: i64) -> u32 {
    frame_of(pulse).div_ceil(BLOCK_FRAMES.into())
}

fn repeated(count: u8) -> Repeats {
    Repeats::new(count, RepeatLevel::Stays).unwrap()
}

/// Returns a stage whose first clip has 4 sixteenths, at 120 BPM.
fn four_steps(notes: impl IntoIterator<Item = Note>) -> Stage {
    let mut stage = Stage::new();
    let settings = ClipSettings::new(
        StepCount::new(4).unwrap(),
        StepLength::Sixteenth,
        ClipSwing::Follows,
    );
    stage.edit(Edit::Settings(ClipId::new(track(0), clip(0)), settings));
    stage.add_notes(0, 0, notes);
    stage
}

#[test]
fn an_early_note_on_the_first_step_plays_in_the_pass_before() {
    let early = note(0, 100, 60).with_micro_timing(-64);
    let mut stage = four_steps([
        early,
        note(0, 100, 61).with_condition(Condition::NotFirstPass),
        note(0, 100, 62)
            .with_micro_timing(-64)
            .with_condition(Condition::FirstPass),
    ]);
    stage.play(1);
    let [played, ..] = stage.blocks(blocks_until(1_930));
    let expected = [
        (0, 60),
        (0, 62),
        (frame_of(900), 60),
        (frame_of(960), 61),
        (frame_of(1_860), 60),
        (frame_of(1_920), 61),
    ];
    assert_eq!(played.notes(), expected);
}

#[test]
fn repeats_of_a_note_share_its_length_and_its_values() {
    let falls = |count| Repeats::new(count, RepeatLevel::Falls).unwrap();
    let rises = |count| Repeats::new(count, RepeatLevel::Rises).unwrap();
    let cases = [
        (repeated(4), vec![100, 100, 100, 100]),
        (falls(4), vec![100, 75, 50, 25]),
        (rises(4), vec![25, 50, 75, 100]),
        (falls(3), vec![100, 67, 33]),
        (rises(1), vec![100]),
    ];
    for (repeats, levels) in cases {
        let long = note(1, 240, 60)
            .with_level(Level::new(100).unwrap())
            .with_pan(Balance::new(-20).unwrap())
            .with_engine_value(Balance::new(30).unwrap())
            .with_fine_offset(FineOffset::new(7).unwrap())
            .with_repeats(repeats);
        let mut stage = four_steps([long]);
        stage.play(1);
        let [played, ..] = stage.blocks(blocks_until(500));
        let part = 240 / i64::from(repeats.count());
        let count = i64::from(repeats.count());
        let starts: Vec<u32> = (0..count).map(|i| frame_of(240 + i * part)).collect();
        let ends: Vec<u32> = (1..=count).map(|i| frame_of(240 + i * part)).collect();
        assert!(played.starts.iter().map(|(frame, _)| *frame).eq(starts));
        assert_eq!(played.end_frames(), ends);
        let heard = played.starts.iter().map(|(_, start)| start);
        assert!(heard.clone().map(|start| start.level().number()).eq(levels));
        for start in heard {
            let values = (start.pan().number(), start.engine_value().number());
            assert_eq!((start.pitch().tenths(), values), (60_070, (-20, 30)));
        }
    }
}

#[test]
fn a_short_note_leaves_out_repeats_that_share_a_pulse() {
    let mut stage = four_steps([note(1, 3, 60).with_repeats(repeated(8))]);
    stage.play(1);
    let [played, ..] = stage.blocks(blocks_until(500));
    let starts = [240, 241, 242].map(|pulse| (frame_of(pulse), 60));
    assert_eq!(played.notes(), starts);
    assert_eq!(played.end_frames().last(), Some(&frame_of(243)));
}

#[test]
fn a_launch_silences_the_early_notes_of_the_steps_that_it_replaces() {
    let early = note(0, 100, 60).with_micro_timing(-64);
    let kept = note(3, 100, 61).with_micro_timing(100);
    let mut stage = four_steps([early, kept]);
    stage.add_notes(0, 1, [note(0, 100, 70).with_micro_timing(-128)]);
    stage.play(1);
    let quarter = Command::Quantization(LaunchQuantization::Quarter);
    stage.sequencer.command(quarter);
    stage.blocks(blocks_until(800));
    stage.launch(0, 1);
    let [played, ..] = stage.blocks(blocks_until(200));
    assert_eq!(
        played.notes(),
        [(frame_of(720 + 93), 61), (frame_of(960), 70)]
    );
}

#[test]
fn an_early_note_plays_at_once_when_its_launch_is_taken_back() {
    let early = note(0, 100, 60)
        .with_micro_timing(-64)
        .with_repeats(repeated(2));
    let mut stage = four_steps([early]);
    stage.play(1);
    let quarter = Command::Quantization(LaunchQuantization::Quarter);
    stage.sequencer.command(quarter);
    stage.blocks(blocks_until(800));
    stage.launch(0, 1);
    let [silent, ..] = stage.blocks(blocks_until(930) - blocks_until(800));
    assert_eq!(silent.starts, []);
    let now = (900..960)
        .find(|pulse| frame_of(*pulse) >= stage.frame)
        .unwrap();
    stage.add_notes(0, 0, [note(2, 10, 61)]);
    stage.sequencer.command(Command::CancelLaunch(track(0)));
    let [played, ..] = stage.blocks(60);
    assert_eq!(
        played.notes(),
        [(frame_of(now), 60), (frame_of(now + 50), 60)]
    );
    assert_eq!(played.end_frames().last(), Some(&frame_of(now + 100)));
}

#[test]
fn a_stop_ends_the_repeats() {
    let mut stage = four_steps([note(0, 960, 60).with_repeats(repeated(8))]);
    stage.play(1);
    stage.blocks(blocks_until(200));
    stage.sequencer.command(Command::Stop);
    let now = stage.frame;
    let [played, ..] = stage.blocks(150);
    assert_eq!((played.notes(), played.end_frames()), (vec![], vec![now]));
}

#[test]
fn a_repeat_that_the_swing_moves_onto_the_end_is_left_out() {
    let mut stage = four_steps([note(1, 3, 60).with_repeats(repeated(3))]);
    let swing = Swing::new(SwingGrid::Sixteenth, 75).unwrap();
    stage.sequencer.command(Command::Swing(swing));
    stage.play(1);
    let [played, ..] = stage.blocks(blocks_until(900));
    assert_eq!(played.notes(), [(frame_of(360), 60)]);
}

#[test]
fn repeats_play_after_any_number_of_starts() {
    let mut stage = four_steps([note(0, 960, 60).with_repeats(repeated(4))]);
    for _ in 0..20 {
        stage.play(1);
        stage.block();
    }
    stage.play(1);
    let [played, ..] = stage.blocks(blocks_until(900));
    assert_eq!(played.starts.len(), 4);
}

#[test]
fn repeats_play_after_any_number_of_releases() {
    let mut stage = four_steps([note(0, 960, 60).with_repeats(repeated(4))]);
    stage.play(1);
    let mut played_blocks = 0;
    let mut starts_until = |stage: &mut Stage, pulse| {
        let count = blocks_until(pulse) - played_blocks;
        played_blocks += count;
        let [played, ..] = stage.blocks(count);
        played.starts.len()
    };
    for pass in 0..20 {
        assert_eq!(starts_until(&mut stage, 960 * pass + 100), 1, "{pass}");
        stage.sequencer.release_all(track(0));
        assert_eq!(starts_until(&mut stage, 960 * pass + 900), 0, "{pass}");
    }
    assert_eq!(starts_until(&mut stage, 960 * 20 + 900), 4);
}

#[test]
fn a_launch_ends_the_repeats() {
    let mut stage = four_steps([note(0, 960, 60).with_repeats(repeated(8))]);
    stage.play(1);
    let sixteenth = Command::Quantization(LaunchQuantization::Sixteenth);
    stage.sequencer.command(sixteenth);
    stage.blocks(blocks_until(130));
    stage.launch(0, 1);
    let [played, ..] = stage.blocks(150);
    assert_eq!(played.notes(), []);
    assert_eq!(played.end_frames(), [frame_of(240)]);
}

#[test]
fn a_released_track_and_a_key_with_the_same_number_end_the_repeats() {
    for has_key in [false, true] {
        let mut stage = four_steps([note(0, 960, 60)
            .with_repeats(repeated(8))
            .with_condition(Condition::FirstPass)]);
        stage.play(1);
        stage.blocks(blocks_until(200));
        let now = stage.frame;
        if has_key {
            stage.press(0, NoteSource::Key(1), 60, 0).unwrap();
        } else {
            stage.sequencer.release_all(track(0));
        }
        let [played, ..] = stage.blocks(blocks_until(3_000));
        assert_eq!(played.end_frames(), [now]);
        assert_eq!(played.starts.len(), usize::from(has_key));
    }
}

#[test]
fn the_fill_switch_and_the_chance_decide_once_for_all_repeats() {
    let fill = note(0, 900, 60)
        .with_repeats(repeated(6))
        .with_condition(Condition::Fill);
    let mut stage = four_steps([fill]);
    stage.sequencer.command(Command::PressFill);
    stage.play(1);
    stage.block();
    stage.sequencer.command(Command::ReleaseFill);
    let [played, ..] = stage.blocks(blocks_until(500));
    assert_eq!(played.starts.len(), 3);
    stage.sequencer.command(Command::PressFill);
    let [played, ..] = stage.blocks(blocks_until(950) - stage.frame / 128);
    assert_eq!(played.starts.len(), 2);

    let half = note(0, 400, 60)
        .with_repeats(repeated(4))
        .with_chance(Chance::new(50).unwrap());
    let mut stage = four_steps([half]);
    stage.play(1);
    let passes = 60;
    let [played, ..] = stage.blocks(blocks_until(960 * passes - 100));
    let mut starts = vec![0; usize::try_from(passes).unwrap()];
    for (frame, _) in played.notes() {
        let pass = (1..passes).filter(|pass| frame_of(960 * pass) <= frame);
        starts[pass.count()] += 1;
    }
    assert!(starts.iter().all(|count| [0, 4].contains(count)));
    let silent = starts.iter().filter(|count| **count == 0).count();
    assert!((15..45).contains(&silent), "{silent}");
}

#[test]
fn the_random_values_differ_between_repeats_and_not_between_runs() {
    let counts = || {
        let mut stage = four_steps([note(0, 900, 60).with_repeats(repeated(8))]);
        stage.play(1);
        let [played, ..] = stage.blocks(blocks_until(4_000));
        let counts = played.starts.iter().map(|(_, start)| start.count());
        counts.collect::<Vec<u32>>()
    };
    let first = counts();
    assert_eq!(first, counts());
    let different: HashSet<u32> = first.iter().copied().collect();
    assert_eq!(different.len(), first.len());
}

#[test]
fn only_the_first_repeat_glides_and_the_next_note_glides_from_the_last() {
    use PreviousNote::{Connected, Ended};
    let glides = |notes: [Note; 3]| {
        let mut stage = four_steps(notes);
        stage.play(1);
        let [played, ..] = stage.blocks(blocks_until(700));
        let starts = played.starts.iter().map(|(_, start)| {
            let from = start.glide().map(|glide| {
                let number = glide.from().tenths() / 1_000;
                (number, glide.previous())
            });
            (start.number().number(), from)
        });
        starts.collect::<Vec<_>>()
    };
    let (first, last) = (note(0, 60, 50), note(2, 60, 70));
    let expected = |previous| {
        vec![
            (50, None),
            (60, Some((50, Ended))),
            (60, None),
            (60, None),
            (70, Some((60, previous))),
        ]
    };
    let connected = note(1, 240, 60).with_repeats(repeated(3));
    assert_eq!(glides([first, connected, last]), expected(Connected));
    let ended = note(1, 239, 60).with_repeats(repeated(3));
    assert_eq!(glides([first, ended, last]), expected(Ended));

    let long = note(1, 480, 60).with_repeats(repeated(2));
    let same = note(2, 60, 60);
    let heard = glides([first, long, same]);
    let expected = [
        (50, None),
        (60, Some((50, Ended))),
        (60, Some((60, Connected))),
    ];
    assert_eq!(heard, expected);
}

#[test]
fn a_chord_that_replaces_a_repeat_glides_with_all_its_notes() {
    for (count, step) in [(2, 2), (3, 3)] {
        let mut stage = four_steps([
            note(1, 720, 60).with_repeats(repeated(3)),
            note(step, 60, 40),
            note(step, 60, 60),
        ]);
        stage.play(1);
        let [played, ..] = stage.blocks(blocks_until(840));
        let glides = played.starts.iter().skip(count - 1).map(|(_, start)| {
            let from = start.glide();
            let from = from.map(|glide| (glide.from().tenths() / 1_000, glide.previous()));
            (start.number().number(), from)
        });
        let from = Some((60, PreviousNote::Connected));
        assert!(glides.eq([(40, from), (60, from)]), "step {step}");
    }
}

#[test]
fn repeats_without_room_in_their_block_leave_the_note_sounding() {
    let mut stage = four_steps([note(0, 80, 60).with_repeats(repeated(8))]);
    stage.play(1);
    for number in 0..15 {
        let source = NoteSource::Key(number);
        stage.press(0, source, 80 + number, 0).unwrap();
    }
    for number in 0..15 {
        stage.release(NoteSource::Key(number), 0).unwrap();
    }
    let tempo = Command::Tempo(Tempo::MAX);
    stage.sequencer.command(tempo);
    let [first, ..] = stage.block();
    let is_note = |number: &&i32| **number == 60;
    let numbers = first.numbers();
    assert_eq!(numbers.iter().filter(is_note).count(), 1);
    assert_eq!(stage.sequencer.refused_starts(track(0)), 1);
    let [played, ..] = stage.blocks(20);
    assert_eq!(played.starts.len(), 6);
    assert_eq!(stage.sequencer.stolen_notes(track(0)), 0);
    assert_eq!(stage.sounding_count(), 0);
}

#[test]
fn a_repeat_steals_no_note_and_counts_as_the_latest_one() {
    let mut stage = four_steps([note(0, 900, 60).with_repeats(repeated(8))]);
    stage.play(1);
    stage.block();
    for number in 0..15 {
        let source = NoteSource::Key(number);
        stage.press(0, source, 80 + number, 0).unwrap();
    }
    stage.blocks(blocks_until(230));
    assert_eq!(stage.sequencer.stolen_notes(track(0)), 0);
    stage.press(0, NoteSource::Key(20), 100, 0).unwrap();
    let [played, ..] = stage.block();
    assert_eq!(stage.sequencer.stolen_notes(track(0)), 1);
    assert_eq!(played.ends.len(), 1);
    let [played, ..] = stage.blocks(blocks_until(200));
    assert!(played.numbers().contains(&60), "the repeats go on");
}

#[test]
fn a_new_swing_leaves_repeats_that_have_begun_alone() {
    let mut stage = four_steps([note(0, 960, 60)
        .with_repeats(repeated(4))
        .with_condition(Condition::FirstPass)]);
    stage.play(1);
    stage.block();
    let swing = Swing::new(SwingGrid::Sixteenth, 75).unwrap();
    stage.sequencer.command(Command::Swing(swing));
    stage.add_notes(0, 0, [note(0, 1, 60)]);
    let [played, ..] = stage.blocks(blocks_until(900));
    let expected = [240, 480, 720].map(|pulse| (frame_of(pulse), 60));
    assert_eq!(played.notes(), expected);
}

#[test]
fn a_new_swing_moves_the_notes_that_have_not_played() {
    let notes = [note(1, 20, 61), note(3, 20, 63).with_micro_timing(64)];
    let mut stage = four_steps(notes);
    stage.play(1);
    let [before, ..] = stage.blocks(blocks_until(650));
    let swing = Swing::new(SwingGrid::Sixteenth, 75).unwrap();
    stage.sequencer.command(Command::Swing(swing));
    let [after, ..] = stage.blocks(blocks_until(1_400) - blocks_until(650));
    assert_eq!(before.notes(), [(frame_of(240), 61)]);
    let expected = [(frame_of(840 + 30), 63), (frame_of(960 + 360), 61)];
    assert_eq!(after.notes(), expected);
}

#[test]
fn an_edit_moves_a_note_until_its_time_has_come() {
    let play = |from: i8, to: i8| {
        let mut stage = four_steps([note(1, 20, 60).with_micro_timing(from)]);
        stage.play(1);
        let [before, ..] = stage.blocks(blocks_until(240));
        stage.add_notes(0, 0, [note(1, 20, 60).with_micro_timing(to)]);
        let [after, ..] = stage.blocks(blocks_until(500));
        (before.notes(), after.notes())
    };
    let at = |pulse| vec![(frame_of(pulse), 60)];
    assert_eq!(play(64, 32), (vec![], at(270)));
    assert_eq!(play(64, -64), (vec![], vec![]));
    assert_eq!(play(-64, 64), (at(180), at(300)));
    assert_eq!(play(-64, -32), (at(180), vec![]));
}

#[test]
fn an_early_note_takes_the_key_that_its_step_locks() {
    let mut stage = Stage::new();
    let degree = Pitch::Degree(Degree::new(0).unwrap());
    let early = Note::new(
        ClipStep::new(2).unwrap(),
        NoteLength::new(20).unwrap(),
        degree,
    );
    stage.add_notes(
        0,
        0,
        [
            early.with_micro_timing(-64),
            early.with_step(note(1, 1, 1).step()),
        ],
    );
    let lane = vave_mod::LaneIndex::new(0).unwrap();
    let key = stage.patches[0]
        .parameter(vave_mod::Place::NoteEffects, 0)
        .unwrap();
    let id = ClipId::new(track(0), clip(0));
    let settings = LaneSettings::new(key, Interpolation::Hold, PhantomStep::Wrap);
    stage.edit(Edit::Lane(id, lane, Some(settings)));
    for (step, choice) in [(0, 1), (2, 6)] {
        let step = ClipStep::new(step).unwrap();
        let value = Norm::for_choice(choice, 13);
        stage.edit(Edit::Value(id, lane, step, Some(value)));
    }
    stage.play(1);
    let [played, ..] = stage.blocks(blocks_until(600));
    let expected = [(frame_of(240), 60), (frame_of(420), 65)];
    assert_eq!(played.notes(), expected);
}

#[test]
fn an_early_note_takes_the_key_that_a_scene_sets_at_its_step() {
    let degree = Pitch::Degree(Degree::new(0).unwrap());
    let on = |step: u8, timing| {
        let step = ClipStep::new(step).unwrap();
        Note::new(step, NoteLength::new(20).unwrap(), degree).with_micro_timing(timing)
    };
    let play = |takes_back: bool| {
        let mut stage = four_steps([on(0, -64), on(1, 0), on(2, -64), on(3, 64)]);
        let scene = SceneIndex::new(0).unwrap();
        let major = (Key::new(5).unwrap(), Mode::Major);
        stage.edit(Edit::SceneMode(scene, Some(major)));
        stage.play(1);
        let [mut played, ..] = stage.block();
        stage.press(0, NoteSource::Key(0), 60, 0).unwrap();
        let quarter = Command::Quantization(LaunchQuantization::Quarter);
        stage.sequencer.command(quarter);
        let scene = Command::Scene(scene, *stage.song.scene(scene));
        stage.sequencer.command(scene);
        if takes_back {
            stage.sequencer.command(Command::CancelScene);
        }
        let [more, ..] = stage.blocks(blocks_until(1_300) - 1);
        played.starts.extend(more.starts);
        played.numbers()
    };
    assert_eq!(play(false), [60, 60, 60, 60, 60, 65, 65]);
    assert_eq!(play(true), [60; 7]);
}

#[test]
fn the_order_in_which_notes_were_added_changes_nothing() {
    let notes = [67, 60, 72, 64].map(|number| note(0, 100, number));
    let play = |notes: &[Note]| {
        let mut stage = four_steps(notes.iter().copied());
        stage.play(1);
        let [played, ..] = stage.block();
        played
    };
    let [first, second, third, fourth] = notes;
    let expected = play(&[second, fourth, first, third]);
    assert_eq!(expected.numbers(), [60, 64, 67, 72]);
    assert_eq!(play(&notes), expected);
    assert_eq!(play(&[third, fourth, second, first]), expected);
}
