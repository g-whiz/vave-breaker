use core::fmt::Write as _;

use vave_dsp::decibels_to_gain;
use vave_engine::{CHANNEL, DISTORTION, FILTER, KIT, MIXER, SYNTHESIZER};
use vave_mod::{
    InsertIndex, Interpolation, LaneIndex, ModulatorKind, Place, Scope, SlotIndex, Source,
};
use vave_project::{Project, ProjectName, SharedModule};
use vave_seq::{
    Balance, Chance, ClipId, ClipIndex, ClipSettings, ClipStep, Command, Condition, Edit, Key,
    LaneSettings, Launch, Level, Mode, Note, NoteLength, NoteNumber, PhantomStep, Pitch,
    SceneIndex, StepCount, StepLength, Swing, SwingGrid, Tempo, TrackIndex,
};

use crate::sound::{self, Result, Sound};

const DRUMS: u8 = 0;
const BASS: u8 = 1;
const PADS: u8 = 2;
const PLUCKS: u8 = 3;

const BAR: u32 = 4;

/// The length of the song with the end of its echoes, in quarter notes.
pub(crate) const QUARTERS: u32 = 18 * BAR + 2;

const SIXTEENTH: u16 = 240;

const KICK: u8 = 0;
const SNARE: u8 = 1;
const CLOSED_HAT: u8 = 2;
const OPEN_HAT: u8 = 3;
const CLAP: u8 = 4;
const TOM: u8 = 5;
const RIM: u8 = 6;
const CYMBAL: u8 = 7;

/// What happens in the song, by the number of the bar.
const EVENTS: [(u32, &str); 8] = [
    (
        1,
        "Pads (A minor, F, C, G) with a low-pass filter that opens over 4 bars, and rim shots and hi-hats",
    ),
    (
        5,
        "Beat with the 808 bass drum, 909 snare, 808 clap, and hi-hats. Bass with a filter envelope and distortion",
    ),
    (
        9,
        "Plucked synthesizer with dotted echoes, and pads whose filter closes and opens again",
    ),
    (12, "Fill in the second half: a snare roll and falling toms"),
    (
        13,
        "Second scene: D minor, A minor, F, and E, a break-like beat, a faster bass line, and denser plucks",
    ),
    (16, "Second fill"),
    (17, "Last chord, A minor, with a bass drum and a cymbal"),
    (18, "Stop. The delay and the reverb fade away"),
];

/// The clip that each scene starts on each of the four tracks.
const SCENES: [[Option<u8>; 4]; 4] = [
    [Some(0), None, Some(0), None],
    [Some(1), Some(0), Some(1), None],
    [Some(1), Some(0), Some(1), Some(0)],
    [Some(2), Some(1), Some(2), Some(1)],
];

/// Describes the song for a listener.
pub(crate) fn table() -> String {
    let mut table = String::from("| Bar | Time | What enters |\n| --- | --- | --- |\n");
    for (bar, event) in EVENTS {
        let tenths = (bar - 1) * BAR * 600 * 100 / u32::from(TEMPO);
        let _is_written = writeln!(
            table,
            "| {bar} | {}.{} s | {event} |",
            tenths / 10,
            tenths % 10
        );
    }
    table
}

/// The level ahead of the limiter, in decibels.
pub(crate) const MASTER_LEVEL: f32 = -0.7;

/// 104 quarter notes per minute.
const TEMPO: u16 = 10_400;

/// Returns the commands of the song, each with the quarter note at which it is given. A launch
/// waits for the next bar.
pub(crate) fn script(project: &Project) -> Result<Vec<(u32, Command)>> {
    let scene = |number: u8| -> Result<Command> {
        let index = SceneIndex::new(number)?;
        Ok(Command::Scene(index, *project.song().scene(index)))
    };
    let start = |bar: u32| (bar - 1) * BAR;
    let mut script = vec![
        (0, scene(0)?),
        (0, Command::Start),
        (start(5) - 2, scene(1)?),
        (start(9) - 2, scene(2)?),
        (start(12) - 1, Command::PressFill),
        (start(13) - 2, scene(3)?),
        (start(13), Command::ReleaseFill),
        (start(16) - 1, Command::PressFill),
        (start(17), Command::ReleaseFill),
    ];
    for track in TrackIndex::all() {
        let last = match track.number() {
            PLUCKS => Launch::Stop,
            _ => Launch::Start(ClipIndex::new(3)?),
        };
        script.push((start(17) - 2, Command::Launch(track, last)));
    }
    script.push((start(18), Command::Stop));
    script.sort_by_key(|(quarter, _)| *quarter);
    Ok(script)
}

pub(crate) fn project() -> Result<Project> {
    let mut project = Project::new();
    project.set_name(ProjectName::new("First music")?);
    project.edit_song(&Edit::Seed(9))?;
    let settings = project.settings_mut();
    *settings = settings
        .with_tempo(Tempo::new(TEMPO)?)
        .with_mode(Key::new(9)?, Mode::NaturalMinor);
    make_drums(&mut project)?;
    make_bass(&mut project)?;
    make_pads(&mut project)?;
    make_plucks(&mut project)?;
    make_mixer(&mut project)?;

    write_drums(&mut project)?;
    write_bass(&mut project)?;
    write_pads(&mut project)?;
    write_plucks(&mut project)?;
    swing(&mut project)?;
    for (scene, clips) in (0..).zip(SCENES) {
        for (track, clip) in TrackIndex::all().zip(clips) {
            let launch = match clip {
                Some(clip) => Launch::Start(ClipIndex::new(clip)?),
                None => Launch::Stop,
            };
            project.edit_song(&Edit::Launch(SceneIndex::new(scene)?, track, launch))?;
        }
    }
    Ok(project)
}

/// Swings the sixteenths of all clips that have them.
fn swing(project: &mut Project) -> Result<()> {
    let grid = SwingGrid::Sixteenth;
    let amount = Swing::new(55)?;
    for track in TrackIndex::all() {
        for clip in ClipIndex::all() {
            let clip = ClipId::new(track, clip);
            let settings = project.song().clip(clip).settings();
            if grid.fits(settings.step_length()) {
                project.edit_song(&Edit::Swing { clip, grid, amount })?;
            }
        }
    }
    Ok(())
}

fn insert(number: u8) -> Result<Place> {
    Ok(Place::Insert(InsertIndex::new(number)?))
}

fn make_drums(project: &mut Project) -> Result<()> {
    let mut sound = Sound::new(project, TrackIndex::new(DRUMS)?);
    sound.module(Place::Instrument, &KIT, &[])?;
    sound.hit(
        KICK,
        "808 kick",
        &[("Decay", 0.7), ("Level", decibels_to_gain(-3.0))],
    )?;
    sound.hit(SNARE, "909 snare", &[("Level", decibels_to_gain(-2.0))])?;
    sound.hit(
        CLOSED_HAT,
        "808 hat cl",
        &[
            ("Level", decibels_to_gain(-9.0)),
            ("Pan", 0.2),
            ("Choke", 1.0),
        ],
    )?;
    sound.hit(
        OPEN_HAT,
        "808 hat op",
        &[
            ("Level", decibels_to_gain(-11.0)),
            ("Pan", 0.2),
            ("Choke", 1.0),
            ("Decay", 0.9),
        ],
    )?;
    sound.hit(
        CLAP,
        "808 clap",
        &[("Level", decibels_to_gain(-8.0)), ("Pan", -0.1)],
    )?;
    sound.hit(
        TOM,
        "909 tom",
        &[("Level", decibels_to_gain(-4.0)), ("Pan", -0.3)],
    )?;
    sound.hit(
        RIM,
        "808 rim",
        &[("Level", decibels_to_gain(-2.0)), ("Pan", -0.4)],
    )?;
    sound.hit(
        CYMBAL,
        "808 cymbal",
        &[
            ("Level", decibels_to_gain(-9.0)),
            ("Pan", 0.3),
            ("Tail decay", 3.0),
        ],
    )?;
    sound.module(
        Place::Channel,
        &CHANNEL,
        &[
            ("Level", decibels_to_gain(-1.0)),
            ("Delay send", decibels_to_gain(-30.0)),
            ("Reverb send", decibels_to_gain(-18.0)),
        ],
    )
}

fn make_bass(project: &mut Project) -> Result<()> {
    let mut sound = Sound::new(project, TrackIndex::new(BASS)?);
    sound.module(
        Place::Instrument,
        &SYNTHESIZER,
        &[
            ("Osc 1 shape", 0.0),
            ("Osc 2 shape", 1.0),
            ("Osc 2 width", 0.5),
            ("Interval", 0.07),
            ("Mix", 0.45),
            ("Cutoff", 190.0),
            ("Resonance", 1.6),
            ("Attack", 0.003),
            ("Decay", 0.5),
            ("Sustain", 0.7),
            ("Release", 0.09),
            ("Voices", 0.0),
            ("Glide time", 0.07),
            ("Glide when", 1.0),
            ("Level", decibels_to_gain(-8.0)),
        ],
    )?;
    let envelope = SlotIndex::new(0)?;
    sound.modulator(
        envelope,
        ModulatorKind::Envelope,
        Scope::Voice,
        &[("Attack", 0.002), ("Decay", 0.28), ("Sustain", 0.1)],
    )?;
    let cutoff = (Place::Instrument, "Cutoff");
    sound.connect(Source::Slot(envelope), cutoff, 0.3)?;
    sound.connect(Source::NoteLevel, cutoff, 0.06)?;
    sound.module(
        insert(0)?,
        &DISTORTION,
        &[("Drive", 12.0), ("Level", decibels_to_gain(-4.0))],
    )?;
    sound.module(insert(1)?, &FILTER, &[("Cutoff", 5000.0)])?;
    sound.module(
        Place::Channel,
        &CHANNEL,
        &[("Level", decibels_to_gain(-5.0))],
    )
}

fn make_pads(project: &mut Project) -> Result<()> {
    let mut sound = Sound::new(project, TrackIndex::new(PADS)?);
    sound.module(
        Place::Instrument,
        &SYNTHESIZER,
        &[
            ("Osc 2 width", 0.3),
            ("Osc 2 shape", 1.0),
            ("Interval", 0.12),
            ("Cutoff", 3200.0),
            ("Attack", 0.35),
            ("Decay", 2.0),
            ("Sustain", 0.8),
            ("Release", 0.9),
            ("Level", decibels_to_gain(-9.0)),
        ],
    )?;
    let [drift, sweep] = [SlotIndex::new(0)?, SlotIndex::new(1)?];
    sound.modulator(
        drift,
        ModulatorKind::Lfo,
        Scope::Voice,
        &[("Rate", 0.31), ("Restart", 0.0)],
    )?;
    sound.connect(
        Source::Slot(drift),
        (Place::Instrument, "Osc 2 width"),
        0.15,
    )?;
    sound.connect(Source::NoteRandom, (Place::Instrument, "Pan"), 0.25)?;
    sound.modulator(
        sweep,
        ModulatorKind::Lfo,
        Scope::Track,
        &[("Division", 9.0), ("Restart", 2.0)],
    )?;
    sound.module(
        insert(0)?,
        &FILTER,
        &[("Cutoff", 1800.0), ("Resonance", 1.6)],
    )?;
    sound.connect(Source::Slot(sweep), (insert(0)?, "Cutoff"), 0.03)?;
    sound.module(insert(1)?, &FILTER, &[("Type", 2.0), ("Cutoff", 110.0)])?;
    sound.module(
        Place::Channel,
        &CHANNEL,
        &[
            ("Level", decibels_to_gain(-4.0)),
            ("Reverb send", decibels_to_gain(-9.0)),
        ],
    )
}

fn make_plucks(project: &mut Project) -> Result<()> {
    let mut sound = Sound::new(project, TrackIndex::new(PLUCKS)?);
    sound.module(
        Place::Instrument,
        &SYNTHESIZER,
        &[
            ("Osc 1 shape", 1.0),
            ("Osc 1 width", 0.35),
            ("Interval", 12.0),
            ("Mix", 0.3),
            ("Cutoff", 700.0),
            ("Resonance", 2.2),
            ("Attack", 0.002),
            ("Decay", 0.45),
            ("Sustain", 0.0),
            ("Release", 0.25),
            ("Level", decibels_to_gain(-6.0)),
        ],
    )?;
    let [envelope, random, pan] = [0, 1, 2].map(SlotIndex::new);
    let (envelope, random, pan) = (envelope?, random?, pan?);
    sound.modulator(
        envelope,
        ModulatorKind::Envelope,
        Scope::Voice,
        &[("Attack", 0.001), ("Decay", 0.3), ("Sustain", 0.0)],
    )?;
    sound.modulator(
        random,
        ModulatorKind::Random,
        Scope::Track,
        &[("Division", 5.0), ("Slew", 0.5), ("Restart", 2.0)],
    )?;
    sound.modulator(
        pan,
        ModulatorKind::Lfo,
        Scope::Track,
        &[("Division", 10.0), ("Restart", 2.0)],
    )?;
    let cutoff = (Place::Instrument, "Cutoff");
    sound.connect(Source::Slot(envelope), cutoff, 0.3)?;
    sound.connect(Source::Slot(random), cutoff, 0.08)?;
    sound.connect(Source::NoteLevel, cutoff, 0.1)?;
    sound.module(insert(0)?, &FILTER, &[("Type", 2.0), ("Cutoff", 260.0)])?;
    sound.module(
        Place::Channel,
        &CHANNEL,
        &[
            ("Level", decibels_to_gain(0.0)),
            ("Delay send", decibels_to_gain(-9.0)),
            ("Reverb send", decibels_to_gain(-15.0)),
        ],
    )?;
    sound.connect(Source::Slot(pan), (Place::Channel, "Pan"), 0.22)
}

fn make_mixer(project: &mut Project) -> Result<()> {
    let mut mixer = SharedModule::new(&MIXER)?;
    for (name, target) in [
        ("Delay note", 8.0),
        ("Feedback", 0.45),
        ("Delay level", decibels_to_gain(-4.0)),
        ("Decay", 2.6),
        ("Reverb level", decibels_to_gain(0.0)),
        ("Master level", decibels_to_gain(MASTER_LEVEL)),
    ] {
        let (number, value) = sound::value(&MIXER, name, target)?;
        mixer.set(number, value)?;
    }
    project.shared_mut()[0] = mixer;
    Ok(())
}

/// A clip that is being written.
struct Clip<'a> {
    project: &'a mut Project,
    id: ClipId,
}

impl<'a> Clip<'a> {
    fn new(
        project: &'a mut Project,
        (track, clip): (u8, u8),
        steps: u8,
        length: StepLength,
    ) -> Result<Self> {
        let id = ClipId::new(TrackIndex::new(track)?, ClipIndex::new(clip)?);
        let settings = ClipSettings::new(StepCount::new(steps)?, length);
        project.edit_song(&Edit::Settings(id, settings))?;
        Ok(Self { project, id })
    }

    fn add(&mut self, note: Note) -> Result<()> {
        Ok(self.project.edit_song(&Edit::Note(self.id, note))?)
    }

    /// Adds hits of the kit, one for each character of `levels` above 0. The levels go from 1
    /// to 9 and spaces separate the beats.
    fn hits(&mut self, hit: u8, levels: &str, condition: Condition) -> Result<()> {
        let steps = levels.chars().filter(|character| *character != ' ');
        for (step, character) in (0..).zip(steps) {
            if let Some(level @ 1..) = character.to_digit(10) {
                let note = note(step, 1, hit, level)?;
                self.add(note.with_condition(condition))?;
            }
        }
        Ok(())
    }

    /// Moves a parameter through `values`, each with its step.
    fn lane(&mut self, place: Place, name: &str, values: &[(u8, f32)]) -> Result<()> {
        let index = LaneIndex::new(0)?;
        let track = self.id.track();
        let parameter = Sound::new(self.project, track).parameter(place, name)?;
        let settings = LaneSettings::new(parameter, Interpolation::Smooth, PhantomStep::Hold);
        self.project
            .edit_song(&Edit::Lane(self.id, index, Some(settings)))?;
        for (step, target) in values {
            let (_, value) = sound::value(&FILTER, name, *target)?;
            let step = ClipStep::new(*step)?;
            self.project
                .edit_song(&Edit::Value(self.id, index, step, Some(value)))?;
        }
        Ok(())
    }
}

/// Returns a note whose length is a number of sixteenths, a little shortened, and whose level
/// goes from 1 to 9.
fn note(step: u8, sixteenths: u16, number: u8, level: u32) -> Result<Note> {
    let length = NoteLength::new(sixteenths * SIXTEENTH - SIXTEENTH / 6)?;
    let level = Level::new(u8::try_from(level * 128 / 9)?)?;
    let pitch = Pitch::Note(NoteNumber::new(number)?);
    Ok(Note::new(ClipStep::new(step)?, length, pitch).with_level(level))
}

fn write_drums(project: &mut Project) -> Result<()> {
    use Condition::{Always, Fill, NotFill};
    let mut intro = Clip::new(project, (DRUMS, 0), 32, StepLength::Sixteenth)?;
    intro.hits(RIM, "0007 0000 0050 0000 0007 0000 0050 0300", Always)?;
    intro.hits(
        CLOSED_HAT,
        "0040 0050 0040 0052 0040 0050 0040 0523",
        Always,
    )?;

    let mut beat = Clip::new(project, (DRUMS, 1), 32, StepLength::Sixteenth)?;
    beat.hits(KICK, "9000 0060 0080 0000 9000 0060 0000 0000", Always)?;
    beat.hits(KICK, "0000 0000 0000 0000 0000 0000 0080 0500", NotFill)?;
    beat.hits(SNARE, "0000 8000 0000 8001 0000 8000 0000 0000", Always)?;
    beat.hits(SNARE, "0000 0000 0000 0000 0000 0000 0000 8000", NotFill)?;
    beat.hits(CLAP, "0000 7000 0000 7000 0000 7000 0000 0000", Always)?;
    beat.hits(CLAP, "0000 0000 0000 0000 0000 0000 0000 7000", NotFill)?;
    beat.hits(
        CLOSED_HAT,
        "7363 7363 7363 7303 7363 7363 0000 0000",
        Always,
    )?;
    beat.hits(
        CLOSED_HAT,
        "0000 0000 0000 0000 0000 0000 7363 7303",
        NotFill,
    )?;
    beat.hits(OPEN_HAT, "0000 0000 0000 0070 0000 0000 0000 0000", Always)?;
    beat.hits(OPEN_HAT, "0000 0000 0000 0000 0000 0000 0000 0070", NotFill)?;
    add_fill(&mut beat, 16)?;

    let mut broken = Clip::new(project, (DRUMS, 2), 64, StepLength::Sixteenth)?;
    broken.hits(
        KICK,
        "9080 0000 0098 0000 9080 0000 0098 0000 9080 0000 0090 0000 0098 0000 0000 0000",
        Always,
    )?;
    broken.hits(
        KICK,
        "0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0090 0000",
        NotFill,
    )?;
    broken.hits(
        SNARE,
        "0000 8003 0300 8003 0000 8003 0300 8003 0000 8003 0300 0080 0300 8003 0000 0000",
        Always,
    )?;
    broken.hits(
        SNARE,
        "0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0300 0080",
        NotFill,
    )?;
    broken.hits(
        CLOSED_HAT,
        "8050 7050 8050 7050 8050 7050 8050 7050 8050 7050 8050 7050 8050 7050 0000 0000",
        Always,
    )?;
    broken.hits(
        CYMBAL,
        "7000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000",
        Condition::FirstPass,
    )?;
    add_fill(&mut broken, 48)?;

    let mut end = Clip::new(project, (DRUMS, 3), 64, StepLength::Sixteenth)?;
    end.hits(KICK, "9", Always)?;
    end.hits(CYMBAL, "8", Always)?;
    end.hits(CLAP, "6", Fill)
}

/// Adds a snare roll and falling toms to the second half of the bar that starts at `bar`.
fn add_fill(clip: &mut Clip<'_>, bar: u8) -> Result<()> {
    for (step, level) in (8..).zip([5, 3, 4, 5, 6, 7, 8, 9]) {
        let snare = note(bar + step, 1, SNARE, level)?;
        clip.add(snare.with_condition(Condition::Fill))?;
    }
    for (step, semitones) in [(9, 9), (11, 5), (12, 5), (14, 0), (15, -3)] {
        let pitch = Balance::new(semitones * 2)?;
        let tom = note(bar + step, 1, TOM, 8)?.with_engine_value(pitch);
        clip.add(tom.with_condition(Condition::Fill))?;
    }
    let kick = note(bar + 8, 1, KICK, 9)?;
    clip.add(kick.with_condition(Condition::Fill))
}

fn write_bass(project: &mut Project) -> Result<()> {
    let mut first = Clip::new(project, (BASS, 0), 64, StepLength::Sixteenth)?;
    for (bar, root) in (0..).zip([33, 29, 36, 31]) {
        for (step, length, interval, level) in [
            (0, 3, 0, 9),
            (3, 2, 0, 6),
            (6, 3, 0, 8),
            (10, 2, 12, 7),
            (12, 1, 7, 6),
            (14, 2, 10, 6),
        ] {
            first.add(note(16 * bar + step, length, root + interval, level)?)?;
        }
    }
    let mut second = Clip::new(project, (BASS, 1), 64, StepLength::Sixteenth)?;
    for (bar, root) in (0..).zip([38, 33, 29, 28]) {
        for (step, length, interval, level) in [
            (0, 2, 0, 9),
            (2, 1, 0, 5),
            (3, 2, 12, 7),
            (6, 1, 0, 6),
            (7, 2, 0, 8),
            (10, 2, 0, 9),
            (12, 1, 12, 7),
            (13, 1, 7, 5),
            (14, 2, 0, 7),
        ] {
            second.add(note(16 * bar + step, length, root + interval, level)?)?;
        }
    }
    let mut end = Clip::new(project, (BASS, 3), 64, StepLength::Sixteenth)?;
    end.add(note(0, 15, 33, 8)?)
}

fn write_pads(project: &mut Project) -> Result<()> {
    const FIRST: [[u8; 3]; 4] = [[57, 60, 64], [57, 60, 65], [55, 60, 64], [55, 59, 62]];
    const SECOND: [[u8; 3]; 4] = [[57, 62, 65], [57, 60, 64], [57, 60, 65], [56, 59, 64]];
    let opening = [(0, 280.0), (8, 900.0), (15, 4200.0)];
    let closing = [(0, 4200.0), (6, 1000.0), (15, 3800.0)];
    let moving = [
        (0, 5000.0),
        (4, 1300.0),
        (8, 4500.0),
        (12, 1100.0),
        (15, 5500.0),
    ];
    let lanes: [&[(u8, f32)]; 3] = [&opening, &closing, &moving];
    for ((clip, chords), lane) in (0..).zip([FIRST, FIRST, SECOND]).zip(lanes) {
        let mut clip = Clip::new(project, (PADS, clip), 16, StepLength::Quarter)?;
        for (bar, chord) in (0..).zip(chords) {
            for number in chord {
                clip.add(note(4 * bar, 16, number, 7)?)?;
            }
        }
        clip.lane(insert(0)?, "Cutoff", lane)?;
    }
    let mut end = Clip::new(project, (PADS, 3), 16, StepLength::Quarter)?;
    for number in [57, 60, 64, 69] {
        end.add(note(0, 15, number, 7)?)?;
    }
    end.lane(insert(0)?, "Cutoff", &[(0, 4500.0), (4, 600.0)])
}

fn write_plucks(project: &mut Project) -> Result<()> {
    let mut first = Clip::new(project, (PLUCKS, 0), 64, StepLength::Sixteenth)?;
    let chords = [
        [69, 72, 76, 83],
        [69, 72, 77, 81],
        [67, 72, 76, 79],
        [67, 71, 74, 81],
    ];
    for (bar, chord) in (0..).zip(chords) {
        for (step, tone, level) in [
            (0, 0, 8),
            (3, 2, 6),
            (6, 1, 7),
            (8, 3, 8),
            (11, 2, 5),
            (14, 1, 6),
        ] {
            first.add(note(16 * bar + step, 1, chord[tone], level)?)?;
        }
    }
    let mut second = Clip::new(project, (PLUCKS, 1), 64, StepLength::Sixteenth)?;
    let chords = [
        [69, 74, 77, 81],
        [69, 72, 76, 81],
        [69, 72, 77, 84],
        [68, 71, 76, 80],
    ];
    for (bar, chord) in (0..).zip(chords) {
        for step in 0..16 {
            let accent = if step % 3 == 0 { 8 } else { 4 };
            let tone = chord[[3, 2, 1, 0, 2, 1][usize::from(step % 6)]];
            let chance = Chance::new(if step % 3 == 0 { 100 } else { 60 })?;
            second.add(note(16 * bar + step, 1, tone, accent)?.with_chance(chance))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_and_launch_of_the_song_finds_notes() -> Result<()> {
        let project = project()?;
        for (track, number) in TrackIndex::all().zip(0..) {
            let mut clips: Vec<_> = SCENES.iter().filter_map(|scene| scene[number]).collect();
            if track.number() != PLUCKS {
                clips.push(3);
            }
            for clip in clips {
                let id = ClipId::new(track, ClipIndex::new(clip)?);
                let clip = project.song().clip(id);
                assert!(clip.notes().next().is_some(), "{id:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn the_script_starts_and_stops_the_song_within_its_length() -> Result<()> {
        let script = script(&project()?)?;
        assert!(script.is_sorted_by_key(|(quarter, _)| *quarter));
        assert!(script[..2].contains(&(0, Command::Start)));
        let (end, last) = script[script.len() - 1];
        assert_eq!(last, Command::Stop);
        assert!(end < QUARTERS);
        Ok(())
    }

    #[test]
    fn the_table_has_a_line_for_each_event() {
        let table = table();
        let lines: Vec<_> = table.lines().skip(2).collect();
        assert_eq!(lines.len(), EVENTS.len());
        assert!(lines[0].starts_with("| 1 | 0.0 s | "));
        assert!(lines[1].starts_with("| 5 | 9.2 s | "));
    }
}
