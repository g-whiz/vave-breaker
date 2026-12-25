use vave_engine::{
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
    CLOSED_HAT, CYMBAL, Hit, KICK_808, Stage, TICK, choke, decay, hit, memory, number,
};
use crate::random::Random;

const SNARE: u8 = 71;
const BLOCK: usize = TICKS * TICK;

/// The blocks in which a ring-down sounds after the one in which it starts.
const RING_DOWN_BLOCKS: u32 = 9;

/// A kit whose 8 hits play the same model, with a record of what sounds on each voice.
struct Song<'a> {
    stage: Stage<'a>,
    cost: VoiceCost,
    groups: [u8; 8],
    /// The first frame and the number of the hit on each voice.
    sounding: [Option<(usize, u8)>; VOICES],
    ring_down_blocks: u32,
    chokes: u32,
}

impl Song<'_> {
    fn load<'n>(&self, hits: &[Hit], notes: &'n [NewNote]) -> TrackLoad<'n> {
        let voices = self.sounding.map(|hit| {
            let (start, number) = hit?;
            let age = u32::try_from(self.stage.frames() - start).unwrap();
            let number = NoteNumber::new(number).unwrap();
            Some(VoiceLoad::new(
                age,
                number,
                self.cost.running(),
                VoiceState::Held,
            ))
        });
        let load = if self.ring_down_blocks > 0 {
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

    /// Returns whether the plan ends the oldest hits. It keeps an older one that a new hit
    /// replaces anyway, and the kit cannot end the hit that goes in its place.
    fn can_follow(&self, plan: TrackPlan) -> bool {
        let hit = |voice: VoiceIndex| self.sounding[usize::from(voice.number())];
        let (ended, kept): (Vec<_>, Vec<_>) =
            VoiceIndex::all().partition(|voice| plan.ends(*voice));
        let newest = ended.into_iter().filter_map(hit).max();
        let oldest = kept.into_iter().filter_map(hit).min();
        newest.is_none() || oldest.is_none() || newest < oldest
    }

    fn end_hits(&mut self, plan: TrackPlan) -> u32 {
        let mut ends = 0;
        for voice in VoiceIndex::all().filter(|voice| plan.ends(*voice)) {
            assert!(self.stage.kit.end_oldest_hit(&mut self.stage.modulation));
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
        assert_eq!(self.count(), self.sounding.iter().flatten().count());
        ends
    }

    fn count(&self) -> usize {
        let (mut kit, mut modulation) = (self.stage.kit.clone(), self.stage.modulation.clone());
        (0..VOICES)
            .take_while(|_| kit.end_oldest_hit(&mut modulation))
            .count()
    }

    /// Plays a block with what the plan leaves, and returns what it costs by the table.
    fn play(&mut self, plan: TrackPlan, hits: &[Hit]) -> u32 {
        let kept = (0..).zip(hits).filter(|(place, _)| !plan.skips(*place));
        let kept: Vec<Hit> = kept.map(|(_, hit)| *hit).collect();
        self.stage.play(&kept);
        let starts = u32::try_from(kept.len()).unwrap();
        let of_start = self.cost.start().minus(self.cost.running()).number();
        let mut cost = starts * of_start;
        let mut ends = self.end_hits(plan);
        for _ in 0..TICKS {
            ends += self.tick();
            let count = u32::try_from(self.sounding.iter().flatten().count()).unwrap();
            cost += count * self.cost.running().number() / 4;
        }
        let mut first = KIT_RING_DOWN_FIRST;
        if self.ring_down_blocks > 0 {
            self.ring_down_blocks -= 1;
            cost += RING_DOWN_LATER.number();
            first = first.minus(RING_DOWN_LATER);
        }
        if ends > 0 {
            self.ring_down_blocks = RING_DOWN_BLOCKS;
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
    for (sound, kind) in [
        (KICK_808, VoiceKind::Kick),
        (SNARE, VoiceKind::Snare),
        (CLOSED_HAT, VoiceKind::Hat),
        (CYMBAL, VoiceKind::Cymbal),
    ] {
        for has_chokes in [false, true] {
            let mut memory = memory();
            let mut song = Song {
                stage: Stage::new(&mut memory),
                cost: kind.cost(),
                groups: [0; 8].map(|_| if has_chokes { random.byte_below(3) } else { 0 }),
                sounding: [None; VOICES],
                ring_down_blocks: 0,
                chokes: 0,
            };
            for (hit, group) in (0..).zip(song.groups) {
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
                        NewNote::new(Frame::new(frame).unwrap(), number, song.cost)
                    })
                    .collect();
                let load = song.load(&hits, &notes);
                let budget = Cycles::new(20_000 + random.below(250_000));
                let plans = [budget, Cycles::new(1_000_000)].map(|budget| plan(&[load], budget));
                let plan = *plans
                    .iter()
                    .find(|plan| song.can_follow(plan.tracks()[0]))
                    .unwrap();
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
