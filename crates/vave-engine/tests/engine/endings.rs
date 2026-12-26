use vave_engine::{
    Recording, SAMPLER, SYNTHESIZER, SampleFormat, TrackReport,
    chops::Chop,
    context::TickContext,
    overload::{
        Cycles, NewNote, Sharing, TrackLoad, TrackPlan, VoiceLoad, VoiceState,
        costs::{RING_DOWN_FIRST, RING_DOWN_FURTHER, RING_DOWN_LATER, TAIL, VoiceCost, VoiceKind},
        plan,
    },
    sampler::Sampler,
    synthesizer::Synthesizer,
    voices::{Placement, Previous},
};
use vave_mod::{
    Norm, PatchChange, Place, SongPosition, TICK_FRAMES, TrackModulation, VOICES, VoiceIndex,
};
use vave_seq::{Level, NoteStart};

use crate::{
    model::{end, note, voice},
    overload::reference::{Item, Note, Track, Voice},
    random::Random,
};

const TICK: usize = TICK_FRAMES as usize;
const BLOCK: u32 = 4 * TICK_FRAMES as u32;

/// The numbers of the parameters of the synthesizer.
const RELEASE: u8 = 13;
const VOICE_COUNT: u8 = 14;
const UNISON: u8 = 21;

/// The highest number of a chop that is set, and the number of notes of the sampler.
const LAST_CHOP: u8 = 3;
const CHOP_NUMBERS: u32 = 6;

enum Instrument {
    Synthesizer(Box<Synthesizer>),
    Sampler(Box<Sampler>),
}

/// What the test knows about a voice.
#[derive(Clone, Copy, Debug)]
struct Known {
    start: u32,
    number: u8,
    held: Option<u16>,
}

#[derive(Clone, Copy, Debug)]
enum Event {
    Start(u8, NoteStart),
    End(u8, u16),
}

impl Event {
    const fn frame(&self) -> u8 {
        match self {
            Self::Start(frame, _) | Self::End(frame, _) => *frame,
        }
    }
}

/// A track that carries out the plans of its core.
struct Player<'a> {
    instrument: Instrument,
    modulation: TrackModulation,
    recordings: [Recording<'a>; 1],
    known: [Option<Known>; VOICES],
    /// The notes whose key is down, whether they sound or not.
    pressed: Vec<u16>,
    next_id: u16,
    limit: u8,
    is_unison: bool,
    block: u32,
}

/// What a track asks for in a block.
struct Request {
    events: Vec<Event>,
    notes: Vec<NewNote>,
    loads: [Option<VoiceLoad>; VOICES],
    /// The same in the plain numbers of the reference.
    track: Track,
}

/// What happened in a block.
struct Outcome {
    cost: u32,
    expected: u32,
    ring_downs: usize,
    takeovers: usize,
    skipped: usize,
    is_silent: bool,
}

impl<'a> Player<'a> {
    fn new(is_sampler: bool, data: &'a [u8]) -> Self {
        let mut modulation = TrackModulation::new();
        let module = if is_sampler { &SAMPLER } else { &SYNTHESIZER };
        let change = PatchChange::Module(Place::Instrument, Some(module));
        modulation.apply(&change).unwrap();
        let recording = Recording::new(SampleFormat::ThreeBit, data, 44_100.0, 5050, 1).unwrap();
        let instrument = if is_sampler {
            let mut sampler = Sampler::new(modulation.patch());
            for number in 0..=LAST_CHOP {
                let chop = Chop::new(0, 0, 1000 + 1000 * u32::from(number)).unwrap();
                sampler.chops_mut().set(number, Some(chop)).unwrap();
            }
            Instrument::Sampler(Box::new(sampler))
        } else {
            Instrument::Synthesizer(Box::new(Synthesizer::new(modulation.patch())))
        };
        let mut player = Self {
            instrument,
            modulation,
            recordings: [recording],
            known: [None; VOICES],
            pressed: Vec::new(),
            next_id: 0,
            limit: 4,
            is_unison: false,
            block: 0,
        };
        if !is_sampler {
            player.set(RELEASE, Norm::saturating(3000));
        }
        player
    }

    fn set(&mut self, number: u8, value: Norm) {
        let patch = self.modulation.patch();
        let parameter = patch.parameter(Place::Instrument, number).unwrap();
        let change = PatchChange::Base(parameter, value);
        self.modulation.apply(&change).unwrap();
    }

    fn costs(&self) -> VoiceCost {
        match self.instrument {
            Instrument::Synthesizer(_) => VoiceKind::Synthesizer.cost(),
            Instrument::Sampler(_) => VoiceKind::ReplacingChop.cost(),
        }
    }

    fn loads(&self) -> [Option<VoiceLoad>; VOICES] {
        let cost = self.costs().running();
        match &self.instrument {
            Instrument::Synthesizer(synthesizer) => synthesizer.voice_loads(cost),
            Instrument::Sampler(sampler) => sampler.voice_loads(cost),
        }
    }

    fn is_ringing_down(&self) -> bool {
        match &self.instrument {
            Instrument::Synthesizer(synthesizer) => synthesizer.is_ringing_down(),
            Instrument::Sampler(sampler) => sampler.is_ringing_down(),
        }
    }

    fn change_voices(&mut self, random: &mut Random) {
        let Instrument::Synthesizer(_) = self.instrument else {
            return;
        };
        let (of_parameter, of_function) = (random.byte_below(4), 1 + random.byte_below(4));
        self.is_unison = random.below(3) == 0;
        self.set(VOICE_COUNT, Norm::for_choice(of_parameter, 4));
        self.set(UNISON, Norm::for_choice(self.is_unison.into(), 2));
        self.limit = of_function.min(of_parameter + 1);
        if let Instrument::Synthesizer(synthesizer) = &mut self.instrument {
            synthesizer.limit_voices(of_function, &mut self.modulation);
        }
    }

    /// Returns the state of a voice, and checks everything else that it reports.
    fn state_of(&self, place: usize, load: VoiceLoad) -> VoiceState {
        let known = self.known[place].unwrap();
        let start = note(0, 0, known.number);
        let age = self.block * BLOCK - known.start;
        let states = if known.held.is_some() {
            [VoiceState::Held, VoiceState::Leaving]
        } else {
            [VoiceState::Released, VoiceState::Leaving]
        };
        let cost = self.costs().running();
        let expected = |state| VoiceLoad::new(age, start.number(), cost, state);
        let state = states.into_iter().find(|state| expected(*state) == load);
        state.unwrap_or_else(|| panic!("{load:?} beside {known:?} at an age of {age}"))
    }

    fn is_silent(&self, start: NoteStart) -> bool {
        match &self.instrument {
            Instrument::Synthesizer(_) => start.level().number() == 0,
            Instrument::Sampler(sampler) => sampler.is_silent(start),
        }
    }

    fn random_events(&mut self, random: &mut Random) -> Vec<Event> {
        let mut events = Vec::new();
        for id in core::mem::take(&mut self.pressed) {
            if random.below(12) == 0 {
                events.push(Event::End(random.byte_below(BLOCK), id));
            } else {
                self.pressed.push(id);
            }
        }
        let count = [0, 0, 0, 1, 1, 2, 5][random.below(7) as usize];
        for _ in 0..count {
            let number = match self.instrument {
                Instrument::Synthesizer(_) => 30 + random.byte_below(40),
                Instrument::Sampler(_) => random.byte_below(CHOP_NUMBERS),
            };
            let level = [0, 40, 90, 128][random.below(4) as usize];
            let frame = random.byte_below(BLOCK);
            let start = note(frame, self.next_id, number).with_level(Level::new(level).unwrap());
            self.pressed.push(self.next_id);
            self.next_id += 1;
            events.push(Event::Start(frame, start));
        }
        events.sort_by_key(Event::frame);
        events
    }

    fn sharing(&self) -> Sharing {
        match self.instrument {
            Instrument::Synthesizer(_) if !self.is_unison => Sharing::Voices(self.limit),
            Instrument::Synthesizer(_) | Instrument::Sampler(_) => Sharing::Single,
        }
    }

    fn cost_of_note(&self) -> VoiceCost {
        let count = if self.is_unison { self.limit } else { 1 };
        self.costs().times(count)
    }

    fn request(&self, events: Vec<Event>) -> Request {
        let cost = self.cost_of_note();
        let notes: Vec<NewNote> = events
            .iter()
            .filter_map(|event| match event {
                Event::Start(_, start) if !self.is_silent(*start) => {
                    Some(NewNote::new(start.frame(), start.number(), cost))
                }
                Event::Start(..) | Event::End(..) => None,
            })
            .collect();
        let loads = self.loads();
        let voices = core::array::from_fn(|place| {
            let state = self.state_of(place, loads[place]?);
            let known = self.known[place].unwrap();
            Some(Voice {
                age: self.block * BLOCK - known.start,
                cost: self.costs().running().number(),
                hit: known.number,
                state,
            })
        });
        let plain = notes.iter().map(|_| Note {
            frame: 0,
            start: cost.start().minus(cost.running()).number(),
            cost: cost.running().number(),
            hit: 0,
        });
        let track = Track {
            sharing: self.sharing(),
            fixed: self.fixed(),
            has_ring_down: self.is_ringing_down(),
            has_chokes: false,
            voices,
            notes: plain.collect(),
        };
        Request {
            events,
            notes,
            loads,
            track,
        }
    }

    fn fixed(&self) -> u32 {
        let has_tail = match &self.instrument {
            Instrument::Synthesizer(_) => false,
            Instrument::Sampler(sampler) => sampler.has_tail(),
        };
        let parts = [(self.is_ringing_down(), RING_DOWN_LATER), (has_tail, TAIL)];
        let parts = parts.into_iter().filter(|(sounds, _)| *sounds);
        parts.map(|(_, cost)| cost.number()).sum()
    }

    fn follow(&mut self, plan: TrackPlan) {
        let modulation = &mut self.modulation;
        match &mut self.instrument {
            Instrument::Synthesizer(synthesizer) => synthesizer.follow_plan(plan, modulation),
            Instrument::Sampler(sampler) => sampler.follow_plan(plan, modulation),
        }
    }

    fn play(&mut self, request: &Request, plan: TrackPlan) -> Outcome {
        let kept = request.track.items().into_iter().filter(|item| match item {
            Item::Voice(place) => !plan.ends(voice(u8::try_from(*place).unwrap())),
            Item::Note(place) => !plan.skips(*place),
        });
        let expected = request.track.cost(&kept.collect::<Vec<_>>());
        let had_ring_down = self.is_ringing_down();
        let mut cost = self.fixed();

        self.follow(plan);
        let running = self.costs().running().number();
        let mut spent = [0; VOICES];
        let mut ring_downs = 0;
        for (index, load) in VoiceIndex::all().zip(self.loads()) {
            let place = usize::from(index.number());
            if load.is_some() {
                spent[place] = running;
            } else if request.loads[place].is_some() {
                assert!(plan.ends(index), "a voice ended without the plan");
                self.known[place] = None;
                ring_downs += 1;
            }
        }
        if ring_downs > 0 {
            let first = if had_ring_down {
                RING_DOWN_FIRST.minus(RING_DOWN_LATER)
            } else {
                RING_DOWN_FIRST
            };
            let further = u32::try_from(ring_downs - 1).unwrap();
            cost += first.number() + further * RING_DOWN_FURTHER.number();
        }

        let before = self.known;
        let (skipped, is_silent) = self.play_events(&request.events, plan, &mut spent);
        let mut takeovers = 0;
        for index in VoiceIndex::all().filter(|index| plan.ends(*index)) {
            let place = usize::from(index.number());
            if let (Some(before), Some(after)) = (before[place], self.known[place]) {
                assert!(before.start < after.start, "{before:?} sounds on");
                takeovers += 1;
            }
        }
        Outcome {
            cost: cost + spent.iter().sum::<u32>(),
            expected,
            ring_downs,
            takeovers,
            skipped,
            is_silent,
        }
    }

    /// Plays the ticks of the block. Returns the number of notes that the plan left out, and
    /// whether the block is silent.
    fn play_events(
        &mut self,
        events: &[Event],
        plan: TrackPlan,
        spent: &mut [u32; VOICES],
    ) -> (usize, bool) {
        let (mut place, mut skipped, mut is_silent) = (0, 0, true);
        for tick in 0..4 {
            let of_tick = events
                .iter()
                .filter(|event| u16::from(event.frame()) / TICK_FRAMES == tick);
            for event in of_tick {
                match *event {
                    Event::End(frame, id) => self.release(frame, id),
                    Event::Start(_, start) => {
                        let is_silent = self.is_silent(start);
                        let placement = self.start(start, spent);
                        assert_eq!(placement == Placement::Silent, is_silent);
                        if !is_silent {
                            if plan.skips(place) {
                                assert_eq!(placement, Placement::Dropped);
                                skipped += 1;
                            }
                            place += 1;
                        }
                    }
                }
            }
            is_silent &= self.render();
        }
        self.block += 1;
        (skipped, is_silent)
    }

    fn release(&mut self, frame: u8, id: u16) {
        let end = end(frame, id);
        let modulation = &mut self.modulation;
        match &mut self.instrument {
            Instrument::Synthesizer(synthesizer) => synthesizer.note_off(end, modulation),
            Instrument::Sampler(sampler) => sampler.note_off(end, modulation),
        }
        for known in self.known.iter_mut().flatten() {
            if known.held == Some(id) {
                known.held = None;
            }
        }
    }

    fn start(&mut self, start: NoteStart, spent: &mut [u32; VOICES]) -> Placement {
        let known = Known {
            start: self.block * BLOCK + u32::from(start.frame().number()),
            number: start.number().number(),
            held: Some(start.id().number()),
        };
        let modulation = &mut self.modulation;
        let placement = match &mut self.instrument {
            Instrument::Synthesizer(synthesizer) => synthesizer.note_on(start, modulation),
            Instrument::Sampler(sampler) => sampler.note_on(start, &self.recordings, modulation),
        };
        let Placement::Started { previous, .. } = placement else {
            return placement;
        };
        let cost = match self.instrument {
            Instrument::Sampler(_) if previous == Previous::Nothing => VoiceKind::Chop.cost(),
            Instrument::Sampler(_) | Instrument::Synthesizer(_) => self.costs(),
        };
        for (place, load) in self.loads().into_iter().enumerate() {
            let cost_of_load = self.costs().running();
            let is_new = load
                == Some(VoiceLoad::new(
                    0,
                    start.number(),
                    cost_of_load,
                    VoiceState::Held,
                ));
            let was_new = self.known[place].is_some_and(|other| {
                other.start / u32::from(TICK_FRAMES) == known.start / u32::from(TICK_FRAMES)
                    && other.number == known.number
            });
            let is_started = matches!(placement, Placement::Started { voice, .. }
                if usize::from(voice.number()) == place);
            if is_started || self.is_unison && is_new && !was_new {
                self.known[place] = Some(known);
                let of_start = cost.start().minus(cost.running()).number();
                spent[place] = spent[place].max(cost.running().number()) + of_start;
            }
        }
        placement
    }

    /// Renders a tick, forgets the voices that have ended, and returns whether it is silent.
    fn render(&mut self) -> bool {
        self.modulation.tick(SongPosition::START);
        let (mut left, mut right) = ([f32::NAN; TICK], [f32::NAN; TICK]);
        let context = TickContext::new(&self.modulation, &self.recordings, 0.0);
        let mut report = TrackReport::new();
        match &mut self.instrument {
            Instrument::Synthesizer(synthesizer) => {
                synthesizer.render(&context, &mut report, &mut left, &mut right);
                synthesizer.finish_tick(&mut self.modulation);
            }
            Instrument::Sampler(sampler) => {
                sampler.render(&context, &mut report, &mut left, &mut right);
                sampler.finish_tick(&mut self.modulation);
            }
        }
        let loads = self.loads();
        for (known, load) in self.known.iter_mut().zip(loads) {
            if load.is_none() {
                *known = None;
            }
        }
        let mut samples = left.iter().chain(&right);
        assert!(samples.clone().all(|sample| sample.is_finite()));
        samples.all(|sample| *sample == 0.0)
    }
}

/// Plays a block of two tracks on a core with this budget.
fn play_block(players: &mut [Player<'_>; 2], requests: &[Request; 2], budget: u32) -> [Outcome; 2] {
    let loads = requests.each_ref().map(|request| {
        let track = &request.track;
        let load = TrackLoad::new(track.sharing, Cycles::new(track.fixed))
            .with_voices(request.loads)
            .with_notes(&request.notes);
        if track.has_ring_down {
            load.with_ring_down()
        } else {
            load
        }
    });
    let [first_plan, second_plan] = plan(&loads, Cycles::new(budget)).tracks();
    let [first, second] = players;
    [
        first.play(&requests[0], first_plan),
        second.play(&requests[1], second_plan),
    ]
}

#[test]
fn instruments_carry_out_random_plans_at_the_cost_of_the_plan() {
    let mut data = vec![0; 1920];
    let mut random = Random::new(99);
    data.fill_with(|| random.byte_below(256));
    for block in data.as_chunks_mut::<192>().0 {
        block[2] = random.byte_below(80);
    }
    let (mut ring_downs, mut takeovers, mut skipped) = (0, 0, 0);
    let (mut exact, mut blocks) = (0, 0);
    for seed in 0..16 {
        let mut random = Random::new(1 + 2 * seed);
        let mut players = [
            Player::new(false, &data),
            Player::new(seed.is_multiple_of(2), &data),
        ];
        for number in 0..400 {
            let requests = players.each_mut().map(|player| {
                if number % 16 == 15 {
                    player.change_voices(&mut random);
                }
                let events = player.random_events(&mut random);
                player.request(events)
            });
            let budget = 20_000 + random.below(260_000);
            for outcome in play_block(&mut players, &requests, budget) {
                let Outcome { cost, expected, .. } = outcome;
                assert!(cost <= expected, "{cost} and not {expected}");
                blocks += 1;
                exact += u32::from(cost == expected);
                ring_downs += outcome.ring_downs;
                takeovers += outcome.takeovers;
                skipped += outcome.skipped;
            }
        }
        for player in &mut players {
            assert_no_note_hangs(player);
        }
    }
    assert!(ring_downs > 1000 && takeovers > 200 && skipped > 500);
    assert!(exact > blocks / 2, "{exact} of {blocks}");
}

/// Lets all keys go and waits for the end of the longest release.
fn assert_no_note_hangs(player: &mut Player<'_>) {
    let events = core::mem::take(&mut player.pressed).into_iter();
    let request = player.request(events.map(|id| Event::End(0, id)).collect());
    player.play(&request, TrackPlan::NOTHING);
    for _ in 0..200 {
        let request = player.request(Vec::new());
        player.play(&request, TrackPlan::NOTHING);
    }
    assert_eq!(player.loads(), [None; VOICES]);
    assert!(!player.is_ringing_down());
    let request = player.request(Vec::new());
    let is_silent = player.play(&request, TrackPlan::NOTHING).is_silent;
    assert!(is_silent, "something still sounds");
}
