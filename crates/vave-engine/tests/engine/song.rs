use vave_dsp::{
    drums::metal::{LOOP_SAMPLES, Loops},
    reverb::Reverb,
};
use vave_engine::{
    CHANNEL, DISTORTION, Engine, FILTER, KIT, Recording, SAMPLER, SYNTHESIZER, SampleFormat,
    StereoBlock, Track, TrackInput,
    chops::{ChopLength, Chops},
    kit::model_descriptor,
    mixer::{DELAY_SAMPLES, Lines, Performance},
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Interpolation, LaneIndex, Modulator, ModulatorKind,
    ModuleDescriptor, Norm, Patch, PatchChange, Place, Scope, SlotIndex, Source, Unit,
};
use vave_seq::{
    BLOCK_FRAMES, Balance, BlockOutput, ClipId, ClipIndex, ClipStep, Command, Edit, Frames,
    LaneSettings, Launch, Level, LiveNote, MELODIC_EFFECTS, Note, NoteLength, NoteNumber,
    NoteSource, PhantomStep, Pitch, Sequencer, Song, TRACKS, TrackIndex,
};

use crate::random::Random;

pub(crate) const BLOCK: usize = BLOCK_FRAMES as usize;

pub(crate) fn track(number: usize) -> TrackIndex {
    TrackIndex::new(u8::try_from(number).unwrap()).unwrap()
}

/// The sounds that several stages play.
pub(crate) struct Material {
    data: [Vec<u8>; 2],
    loops: Box<[i16; LOOP_SAMPLES]>,
}

impl Material {
    /// Creates noise as compressed samples of both formats.
    pub(crate) fn new() -> Self {
        let mut random = Random::new(23);
        let data = [(192, 60), (256, 12)].map(|(bytes, blocks)| {
            let mut data = vec![0; bytes * blocks];
            data.fill_with(|| random.byte_below(256));
            for block in data.chunks_mut(bytes) {
                block[2] = random.byte_below(70);
            }
            data
        });
        Self {
            data,
            loops: vec![0; LOOP_SAMPLES].try_into().unwrap(),
        }
    }

    /// Returns a recording of 3 bits with a bar, one of 4 bits, and the loops.
    pub(crate) fn lend(&mut self) -> (Vec<Recording<'_>>, Loops<'_>) {
        let [three, four] = &self.data;
        let recording =
            |format, data, samples| Recording::new(format, data, 22_050.0, samples, 1).unwrap();
        let recordings = vec![
            recording(SampleFormat::ThreeBit, three, 60 * 505),
            recording(SampleFormat::FourBit, four, 12 * 505),
        ];
        (recordings, Loops::new(&mut self.loops))
    }
}

/// Everything around the engine: a song with its patches and chops, and the sequencer.
#[derive(Clone)]
pub(crate) struct Stage<'a> {
    pub(crate) sequencer: Box<Sequencer>,
    pub(crate) song: Box<Song>,
    pub(crate) patches: Box<[Patch; TRACKS]>,
    pub(crate) chops: [Chops; TRACKS],
    pub(crate) events: Box<BlockOutput>,
    recordings: Vec<Recording<'a>>,
    loops: Loops<'a>,
    /// What the engine has not heard of yet: whole patches and single changes.
    loads: [bool; TRACKS],
    changes: [Vec<PatchChange>; TRACKS],
}

impl<'a> Stage<'a> {
    pub(crate) fn new((recordings, loops): &(Vec<Recording<'a>>, Loops<'a>)) -> Self {
        let mut chops = Chops::new();
        chops
            .divide(0, &recordings[0], ChopLength::Sixteenth)
            .unwrap();
        Self {
            sequencer: Box::new(Sequencer::new()),
            song: Box::new(Song::new()),
            patches: Box::new([const { Patch::new() }; TRACKS]),
            chops: [const { Chops::new() }; TRACKS].map(|_| chops.clone()),
            events: Box::new(BlockOutput::new()),
            recordings: recordings.clone(),
            loops: *loops,
            loads: [false; TRACKS],
            changes: [const { Vec::new() }; TRACKS],
        }
    }

    /// Changes a patch, and lets the track do the same in the next block.
    pub(crate) fn change(&mut self, track: usize, change: PatchChange) {
        self.patches[track].apply(&change).unwrap();
        if !self.loads[track] {
            self.changes[track].push(change);
        }
    }

    pub(crate) fn set(&mut self, track: usize, place: Place, number: u8, value: Norm) {
        let parameter = self.patches[track].parameter(place, number).unwrap();
        self.change(track, PatchChange::Base(parameter, value));
    }

    /// Lets the track take its whole patch in the next block, without the single changes.
    pub(crate) fn load(&mut self, track: usize) {
        self.loads[track] = true;
        self.changes[track].clear();
    }

    /// Puts an instrument and a channel into a patch, with the full level of the channel.
    pub(crate) fn equip(&mut self, track: usize, instrument: &'static ModuleDescriptor) {
        self.change(
            track,
            PatchChange::Module(Place::Instrument, Some(instrument)),
        );
        self.change(track, PatchChange::Module(Place::Channel, Some(&CHANNEL)));
        self.set(track, Place::Channel, 4, Norm::ONE);
        if instrument.kind() == KIT.kind() {
            for (hit, entry) in (0..).zip([66, 71, 75, 76, 77, 1, 2, 65]) {
                self.select(track, hit, entry);
            }
        }
    }

    /// Selects a sound of a hit, with the default values of a drum model.
    pub(crate) fn select(&mut self, track: usize, hit: u8, entry: u8) {
        let first = 16 * hit;
        self.set(track, Place::Instrument, first, Norm::for_choice(entry, 81));
        for number in 1..15 {
            if let Some(parameter) = model_descriptor(entry, number) {
                let value = parameter.default_value();
                self.set(track, Place::Instrument, first + number, value);
            }
        }
    }

    /// Presses a key at a frame of the song, which sounds one block later.
    pub(crate) fn press(&mut self, track_number: usize, frame: usize, key: u8, note: (u8, u8)) {
        let (number, level) = note;
        let pitch = Pitch::Note(NoteNumber::new(number).unwrap());
        let note = LiveNote::new(NoteSource::Key(key), pitch, Level::new(level).unwrap());
        let arrival = Frames::new(u32::try_from(frame).unwrap());
        self.sequencer
            .note_on(track(track_number), note, arrival)
            .unwrap();
    }

    pub(crate) fn next_block(&mut self) {
        self.sequencer
            .next_block(&self.song, &self.patches, &mut self.events);
        for track in TrackIndex::all() {
            let patch = &mut self.patches[usize::from(track.number())];
            for change in self.events.patch_changes(track) {
                patch.apply(&change).unwrap();
            }
        }
    }

    pub(crate) fn input(&self, number: usize) -> TrackInput<'_> {
        let input = TrackInput::new(track(number), &self.events, &self.recordings)
            .with_chops(&self.chops[number])
            .with_loops(self.loops)
            .with_changes(&self.changes[number]);
        if self.loads[number] {
            input.with_patch(&self.patches[number])
        } else {
            input
        }
    }

    /// Forgets what the tracks have taken in this block.
    pub(crate) fn finish_block(&mut self) {
        self.loads = [false; TRACKS];
        self.changes.iter_mut().for_each(Vec::clear);
    }

    pub(crate) fn recordings(&self) -> &[Recording<'a>] {
        &self.recordings
    }

    pub(crate) const fn loops(&self) -> Loops<'a> {
        self.loops
    }

    /// Fills two clips of each track with random notes and lanes, and starts the first ones.
    pub(crate) fn fill(&mut self, random: &mut Random) {
        for track in TrackIndex::all() {
            let number = usize::from(track.number());
            let module = self.patches[number].module(Place::Instrument);
            let is_melodic = module.map(ModuleDescriptor::kind) == Some(SYNTHESIZER.kind());
            for clip in 0..2 {
                let id = ClipId::new(track, ClipIndex::new(clip).unwrap());
                for _ in 0..24 {
                    let step = ClipStep::new(random.byte_below(16)).unwrap();
                    let pitch = if is_melodic {
                        30 + random.byte_below(50)
                    } else {
                        random.byte_below(9)
                    };
                    let length = u16::try_from(1 + random.below(1000)).unwrap();
                    let signed = |value: u8| i8::try_from(i16::from(value) - 64).unwrap();
                    let note = Note::new(
                        step,
                        NoteLength::new(length).unwrap(),
                        Pitch::Note(NoteNumber::new(pitch).unwrap()),
                    )
                    .with_level(Level::new(random.byte_below(129)).unwrap())
                    .with_pan(Balance::new(signed(random.byte_below(129))).unwrap())
                    .with_engine_value(Balance::new(signed(random.byte_below(129))).unwrap());
                    let _is_full = self.song.apply(&Edit::Note(id, note)).is_err();
                }
                self.fill_lanes(random, number, id);
            }
            let launch = Launch::Start(ClipIndex::new(0).unwrap());
            self.sequencer.command(Command::Launch(track, launch));
        }
        self.sequencer.command(Command::Start);
    }

    fn fill_lanes(&mut self, random: &mut Random, track: usize, clip: ClipId) {
        let places = [Place::Instrument, Place::Channel];
        let parameters: Vec<_> = places
            .iter()
            .flat_map(|place| self.patches[track].parameters(*place))
            .map(|(_, parameter)| parameter)
            .collect();
        for lane in LaneIndex::all().take(3) {
            let choice = random.below(u32::try_from(parameters.len()).unwrap());
            let parameter = parameters[usize::try_from(choice).unwrap()];
            let settings = LaneSettings::new(parameter, Interpolation::Linear, PhantomStep::Wrap);
            if self
                .song
                .apply(&Edit::Lane(clip, lane, Some(settings)))
                .is_err()
            {
                continue;
            }
            for step in [0, 5, 11] {
                let step = ClipStep::new(step).unwrap();
                let value = Norm::saturating(u16::try_from(random.below(32_769)).unwrap());
                let edit = Edit::Value(clip, lane, step, Some(value));
                self.song.apply(&edit).unwrap();
            }
        }
    }

    /// Fills the patch of a track with an instrument, inserts, modulators, and connections.
    pub(crate) fn randomize(
        &mut self,
        random: &mut Random,
        track: usize,
        instrument: &'static ModuleDescriptor,
    ) {
        self.equip(track, instrument);
        if instrument.kind() == SYNTHESIZER.kind() {
            let effects = PatchChange::Module(Place::NoteEffects, Some(&MELODIC_EFFECTS));
            self.change(track, effects);
        }
        for insert in vave_mod::InsertIndex::all() {
            let module = [None, Some(&FILTER), Some(&DISTORTION)][random.below(3) as usize];
            self.change(track, PatchChange::Module(Place::Insert(insert), module));
            self.randomize_values(random, track, Place::Insert(insert));
        }
        self.randomize_values(random, track, Place::Instrument);
        self.randomize_values(random, track, Place::Channel);
        self.set(track, Place::Channel, 4, Norm::saturating(30_000));
        let kinds = [
            ModulatorKind::Lfo,
            ModulatorKind::Envelope,
            ModulatorKind::Steps,
            ModulatorKind::Random,
        ];
        for (slot, kind) in SlotIndex::all().zip(kinds) {
            let scope = [Scope::Track, Scope::Voice][random.below(2) as usize];
            let modulator = Modulator::new(kind, scope);
            self.change(track, PatchChange::Slot(slot, Some(modulator)));
        }
        let places = [Place::Instrument, Place::Channel];
        let targets: Vec<_> = places
            .iter()
            .flat_map(|place| self.patches[track].parameters(*place))
            .map(|(_, parameter)| parameter)
            .collect();
        for place in ConnectionIndex::all().take(20) {
            let slot = SlotIndex::new(place.number() % 4).unwrap();
            let target = targets[random.below(u32::try_from(targets.len()).unwrap()) as usize];
            let amount = i16::try_from(random.below(20_000)).unwrap() - 10_000;
            let amount = Amount::new(amount).unwrap();
            let connection = Connection::new(Source::Slot(slot), target, amount);
            let change = PatchChange::Connection(place, Some(connection));
            if self.patches[track].apply(&change).is_ok() {
                self.changes[track].push(change);
            }
        }
    }

    /// Sets some of the parameters of a module, but no level, so that each track is heard.
    fn randomize_values(&mut self, random: &mut Random, track: usize, place: Place) {
        let parameters: Vec<_> = self.patches[track]
            .parameters(place)
            .filter(|(descriptor, _)| descriptor.unit() != Unit::Decibels)
            .map(|(_, parameter)| parameter)
            .collect();
        for parameter in parameters {
            if random.below(3) == 0 {
                let value = Norm::saturating(u16::try_from(random.below(32_769)).unwrap());
                self.change(track, PatchChange::Base(parameter, value));
            }
        }
    }
}

/// A stage with four different tracks and random settings, notes, and lanes: a kit, a
/// sampler, and two synthesizers.
pub(crate) fn random_song<'a>(material: &(Vec<Recording<'a>>, Loops<'a>), seed: u32) -> Stage<'a> {
    let mut random = Random::new(seed);
    let mut stage = Stage::new(material);
    stage.song.apply(&Edit::Seed(seed)).unwrap();
    for (number, instrument) in [&KIT, &SAMPLER, &SYNTHESIZER, &SYNTHESIZER]
        .into_iter()
        .enumerate()
    {
        stage.randomize(&mut random, number, instrument);
        stage.load(number);
    }
    stage.fill(&mut random);
    stage
}

/// The memory of the shared effects.
pub(crate) struct Effects {
    delay: Box<[i16; DELAY_SAMPLES]>,
    reverb: Box<[i16; Reverb::LINE_SAMPLES]>,
}

impl Effects {
    pub(crate) fn new() -> Self {
        Self {
            delay: vec![0; DELAY_SAMPLES].try_into().unwrap(),
            reverb: vec![0; Reverb::LINE_SAMPLES].try_into().unwrap(),
        }
    }

    pub(crate) fn lines(&mut self) -> Lines<'_> {
        Lines::new(&mut self.delay, &mut self.reverb)
    }

    pub(crate) fn split(
        &mut self,
    ) -> (&mut [i16; DELAY_SAMPLES], &mut [i16; Reverb::LINE_SAMPLES]) {
        (&mut self.delay, &mut self.reverb)
    }
}

/// Renders a block in the usual order on one core.
pub(crate) fn render(
    engine: &mut Engine,
    stage: &mut Stage<'_>,
    effects: &mut Effects,
    performance: &Performance,
) -> StereoBlock {
    stage.next_block();
    let (tracks, mixer) = engine.split();
    for (number, track) in tracks.iter_mut().enumerate() {
        track.render(&stage.input(number));
    }
    let mut output = StereoBlock::SILENT;
    mixer.mix(
        tracks.each_ref().map(Track::audio),
        performance,
        &stage.events,
        &mut effects.lines(),
        &mut output,
    );
    stage.finish_block();
    output
}

pub(crate) fn bits<'s>(samples: impl IntoIterator<Item = &'s f32>) -> Vec<u32> {
    samples.into_iter().map(|sample| sample.to_bits()).collect()
}
