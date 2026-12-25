use core::{array, mem};

use vave_dsp::{RingDown, drums::metal::LOOP_SAMPLES};
use vave_engine::{
    Recording, SampleFormat,
    overload::{
        Cycles, NewNote, Sharing, TrackLoad, TrackPlan, VoiceLoad, VoiceState,
        costs::{
            KIT_RING_DOWN_FIRST, KIT_RING_DOWN_FURTHER, RING_DOWN_LATER, VoiceCost, VoiceKind,
        },
        plan,
    },
    voices::{Placement, Previous},
};
use vave_mod::{VOICES, VoiceIndex};
use vave_seq::{Frame, NoteNumber, TICKS};

use super::stage::{
    CLAVES, CLOSED_HAT, COWBELL, CYMBAL, Hit, KICK_808, NOISE, OPEN_HAT, Stage, TICK, choke,
    constant, decay, hit, memory, number, sound,
};
use crate::random::Random;

const SNARE: u8 = 71;
const LAST: u8 = 80;
const BLOCK: usize = TICKS * TICK;

/// A kit with a record of what sounds on each voice.
struct Song<'a> {
    stage: Stage<'a>,
    /// What each of the 8 hits plays.
    kinds: [VoiceKind; 8],
    groups: [u8; 8],
    /// The first frame and the number of the hit on each voice.
    sounding: [Option<(usize, u8)>; VOICES],
    /// The frame at which the ring-down is over at the latest.
    ring_down_end: usize,
    chokes: u32,
}

impl Song<'_> {
    fn cost(&self, number: u8) -> VoiceCost {
        self.kinds[usize::from(number)].cost()
    }

    fn load<'n>(&self, hits: &[Hit], notes: &'n [NewNote]) -> TrackLoad<'n> {
        let voices = self.stage.kit.sounding_hits().map(|hit| {
            let hit = hit?;
            let cost = hit.kind().cost().running();
            Some(VoiceLoad::new(
                hit.age(),
                hit.number(),
                cost,
                VoiceState::Held,
            ))
        });
        let load = if self.stage.kit.is_ringing_down() {
            TrackLoad::new(Sharing::Hits, RING_DOWN_LATER).with_ring_down()
        } else {
            TrackLoad::new(Sharing::Hits, Cycles::ZERO)
        };
        let load = if self.can_choke(hits) {
            load.with_chokes()
        } else {
            load
        };
        load.with_voices(voices).with_notes(notes)
    }

    /// Returns whether a new hit shares its group with a hit that has another number.
    fn can_choke(&self, hits: &[Hit]) -> bool {
        let group = |number: u8| self.groups[usize::from(number)];
        let new = || hits.iter().map(|hit| hit.number);
        let old = self.sounding.iter().flatten().map(|(_, number)| *number);
        let all: Vec<u8> = old.chain(new()).collect();
        new().any(|number| {
            let mut others = all.iter().filter(|other| **other != number);
            group(number) != 0 && others.any(|other| group(*other) == group(number))
        })
    }

    fn end_hits(&mut self, plan: TrackPlan) -> u32 {
        let mut ends = 0;
        for voice in VoiceIndex::all().filter(|voice| plan.ends(*voice)) {
            self.stage.kit.end_hit(voice, &mut self.stage.modulation);
            self.sounding[usize::from(voice.number())] = None;
            ends += 1;
        }
        ends
    }

    /// Renders a tick and returns how many hits went into the ring-down.
    fn tick(&mut self) -> u32 {
        let tick_start = self.stage.frames();
        let before = self.stage.placements.len();
        let mut due = self.stage.hits_until(tick_start + TICK).into_iter();
        self.stage.tick();
        let mut ends = 0;
        let mut started = Vec::new();
        for placement in &self.stage.placements[before..] {
            let hit = due.next().unwrap();
            let Placement::Started { voice, previous } = *placement else {
                continue;
            };
            ends += u32::from(previous == Previous::Sounding);
            started.retain(|other| *other != voice);
            started.push(voice);
            self.sounding[usize::from(voice.number())] = Some((hit.frame, hit.number));
        }
        for (place, voice) in started.iter().enumerate() {
            let (_, number) = self.sounding[usize::from(voice.number())].unwrap();
            let group = self.groups[usize::from(number)];
            for other in VoiceIndex::all().filter(|other| other != voice) {
                let Some((start, number)) = self.sounding[usize::from(other.number())] else {
                    continue;
                };
                let is_waiting = started[place..].contains(&other);
                if group == 0 || self.groups[usize::from(number)] != group || is_waiting {
                    continue;
                }
                self.sounding[usize::from(other.number())] = None;
                self.chokes += 1;
                ends += u32::from(start < tick_start);
            }
        }
        self.compare_report();
        ends
    }

    /// Compares what the kit reports with the record.
    fn compare_report(&self) {
        let reported = self.stage.kit.sounding_hits().map(|hit| {
            let hit = hit?;
            let start = self.stage.frames() - usize::try_from(hit.age()).unwrap();
            Some((start, hit.number().number(), hit.kind(), hit.choke_group()))
        });
        let expected = self.sounding.map(|hit| {
            let (start, number) = hit?;
            let place = usize::from(number);
            Some((start, number, self.kinds[place], self.groups[place]))
        });
        assert_eq!(reported, expected);
    }

    /// Plays a block with what the plan leaves, and returns what it costs by the table.
    fn play(&mut self, plan: TrackPlan, hits: &[Hit]) -> u32 {
        let kept = (0..).zip(hits).filter(|(place, _)| !plan.skips(*place));
        let kept: Vec<Hit> = kept.map(|(_, hit)| *hit).collect();
        self.stage.play(&kept);
        let of_start = |hit: &Hit| {
            let cost = self.cost(hit.number);
            cost.start().minus(cost.running()).number()
        };
        let mut cost: u32 = kept.iter().map(of_start).sum();
        let had_ring_down = self.stage.kit.is_ringing_down();
        assert!(!had_ring_down || self.ring_down_end > self.stage.frames());
        let mut ends = 0;
        let mut ended = self.end_hits(plan);
        for _ in 0..TICKS {
            let start = self.stage.frames();
            ended += self.tick();
            if ended > 0 {
                self.ring_down_end = start + RingDown::FRAMES;
            }
            ends += mem::take(&mut ended);
            let sounding = self.sounding.iter().flatten();
            let running = sounding.map(|(_, number)| self.cost(*number).running().number());
            cost += running.sum::<u32>() / 4;
        }
        let mut first = KIT_RING_DOWN_FIRST;
        if had_ring_down {
            cost += RING_DOWN_LATER.number();
            first = first.minus(RING_DOWN_LATER);
        }
        if ends > 0 {
            cost += first.number() + (ends - 1) * KIT_RING_DOWN_FURTHER.number();
        }
        cost
    }
}

/// Returns up to 5 hits at different frames of the block that begins at `start`.
fn random_hits(random: &mut Random, start: usize) -> Vec<Hit> {
    let count = random.below(6).saturating_sub(random.below(4));
    let mut frames: Vec<usize> = (0..count)
        .map(|_| usize::from(random.byte_below(128)))
        .collect();
    frames.sort_unstable();
    frames.dedup();
    let hits = frames.into_iter();
    hits.map(|frame| hit(start + frame, random.byte_below(8)))
        .collect()
}

#[test]
fn a_kit_with_chokes_never_costs_more_than_its_plan() {
    let mut random = Random::new(31);
    let (mut full, mut tight, mut chokes) = (0, 0, 0);
    let kinds = [
        (KICK_808, VoiceKind::Kick),
        (SNARE, VoiceKind::Snare),
        (CLOSED_HAT, VoiceKind::Hat),
        (CYMBAL, VoiceKind::Cymbal),
    ];
    let [kick, snare, hat, cymbal] = kinds.map(|kind| [kind; 8]);
    let mixed = array::from_fn(|hit| kinds[hit % 4]);
    for sounds in [kick, snare, hat, cymbal, mixed] {
        for has_chokes in [false, true] {
            let mut memory = memory();
            let mut song = Song {
                stage: Stage::new(&mut memory),
                kinds: sounds.map(|(_, kind)| kind),
                groups: [0; 8].map(|_| if has_chokes { random.byte_below(3) } else { 0 }),
                sounding: [None; VOICES],
                ring_down_end: 0,
                chokes: 0,
            };
            for ((hit, group), (sound, _)) in (0..).zip(song.groups).zip(sounds) {
                song.stage.select(hit, sound);
                song.stage.set(hit, number::DECAY, decay(4.0));
                song.stage.set(hit, number::CHOKE, choke(group));
            }
            for _ in 0..150 {
                let start = song.stage.frames();
                let hits = random_hits(&mut random, start);
                let notes: Vec<NewNote> = hits
                    .iter()
                    .map(|hit| {
                        let frame = u8::try_from(hit.frame % BLOCK).unwrap();
                        let number = NoteNumber::new(hit.number).unwrap();
                        NewNote::new(Frame::new(frame).unwrap(), number, song.cost(hit.number))
                    })
                    .collect();
                let load = song.load(&hits, &notes);
                let budget = Cycles::new(20_000 + random.below(250_000));
                let plan = plan(&[load], budget);
                let [of_track] = plan.tracks();
                if of_track == TrackPlan::NOTHING {
                    full += 1;
                } else {
                    tight += 1;
                }
                let (spent, planned) = (song.play(of_track, &hits), plan.cost().number());
                assert!(spent <= planned, "{spent} of {planned}: {hits:?}");
            }
            assert_eq!(song.chokes > 0, has_chokes);
            chokes += song.chokes;
        }
    }
    assert!(
        full > 300 && tight > 300 && chokes > 100,
        "{full} {tight} {chokes}"
    );
}

/// Returns a stage on whose voices 0 to 3 a bass drum, a snare, a hi-hat, and a cymbal
/// sound.
fn mixed_stage(memory: &mut [i16; LOOP_SAMPLES]) -> Stage<'_> {
    let mut stage = Stage::new(memory);
    for (number, sound) in (0..).zip([KICK_808, SNARE, CLOSED_HAT, CYMBAL]) {
        stage.select(number, sound);
        stage.set(number, number::DECAY, decay(4.0));
        stage.play(&[hit(usize::from(number) * 40, number)]);
    }
    stage.run(1024);
    stage
}

#[test]
fn a_plan_ends_exactly_the_hits_that_it_names() {
    let mut memory = memory();
    let mut stage = mixed_stage(&mut memory);
    let (kit, modulation) = (stage.kit.clone(), stage.modulation.clone());
    let before = kit.sounding_hits();
    assert!(before.iter().all(Option::is_some));
    let sounds: [Vec<f32>; 16] = array::from_fn(|ended| {
        (stage.kit, stage.modulation) = (kit.clone(), modulation.clone());
        for voice in VoiceIndex::all().filter(|voice| ended >> voice.number() & 1 != 0) {
            stage.kit.end_hit(voice, &mut stage.modulation);
            stage.kit.end_hit(voice, &mut stage.modulation);
        }
        let expected = array::from_fn(|voice| before[voice].filter(|_| ended >> voice & 1 == 0));
        assert_eq!(stage.kit.sounding_hits(), expected);
        assert_eq!(stage.kit.is_ringing_down(), ended != 0);
        let start = stage.audio[0].len();
        for _ in 0..8 {
            stage.tick();
        }
        stage.audio[0].split_off(start)
    });
    let [all, .., none] = &sounds;
    let halves = sounds.iter().zip(sounds.iter().rev());
    for (ended, (first, second)) in halves.enumerate() {
        for ((first, second), (all, none)) in first.iter().zip(second).zip(all.iter().zip(none)) {
            let difference = first + second - all - none;
            assert!(difference.abs() < 1e-6, "{ended:04b}: {difference}");
        }
    }
}

#[test]
fn a_kit_reports_what_each_sound_costs() {
    let small = constant(SampleFormat::ThreeBit, 1000, 4);
    let large = constant(SampleFormat::FourBit, 1000, 4);
    let recordings = [
        Recording::new(SampleFormat::ThreeBit, &small, 44_100.0, 2000, 1).unwrap(),
        Recording::new(SampleFormat::FourBit, &large, 44_100.0, 2000, 1).unwrap(),
    ];
    for (entry, kind) in [
        (0, VoiceKind::Tone),
        (1, VoiceKind::Recording),
        (2, VoiceKind::LargeRecording),
        (3, VoiceKind::Tone),
        (NOISE, VoiceKind::Noise),
        (KICK_808, VoiceKind::Kick),
        (SNARE, VoiceKind::Snare),
        (CLAVES, VoiceKind::Snare),
        (CLOSED_HAT, VoiceKind::Hat),
        (OPEN_HAT, VoiceKind::Hat),
        (CYMBAL, VoiceKind::Cymbal),
        (COWBELL, VoiceKind::Cowbell),
        (LAST, VoiceKind::Clap),
    ] {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory).with_recordings(&recordings);
        if entry > NOISE {
            stage.select(5, entry);
        } else {
            stage.set(5, number::SAMPLE, sound(entry));
        }
        stage.set(5, number::CHOKE, choke(3));
        assert_eq!(stage.kit.sounding_hits(), [None; VOICES]);
        stage.play(&[hit(7, 5)]);
        stage.tick();
        let [Some(hit), None, None, None] = stage.kit.sounding_hits() else {
            panic!("{entry}: {:?}", stage.kit.sounding_hits());
        };
        assert_eq!(hit.kind(), kind, "{entry}");
        assert_eq!((hit.number().number(), hit.choke_group()), (5, 3));
        assert_eq!(hit.age(), 25);
        stage.set(5, number::CHOKE, choke(1));
        stage.tick();
        let hit = stage.kit.sounding_hits()[0].unwrap();
        assert_eq!((hit.choke_group(), hit.age()), (3, 57));
    }
}
