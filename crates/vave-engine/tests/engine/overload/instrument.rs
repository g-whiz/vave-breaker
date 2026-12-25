use vave_dsp::TICK_FRAMES;
use vave_engine::{
    overload::{
        Cycles, NewNote, Sharing, TrackLoad, TrackPlan, VoiceLoad, VoiceState,
        costs::{
            KIT_RING_DOWN_FIRST, KIT_RING_DOWN_FURTHER, RING_DOWN_FIRST, RING_DOWN_FURTHER,
            RING_DOWN_LATER, VoiceCost,
        },
        plan,
    },
    voices::{Placement, Previous, Voices},
};
use vave_mod::{VOICES, VoiceIndex};
use vave_seq::BLOCK_FRAMES;

use super::{new_note, number};
use crate::{
    model::{end, note},
    random::Random,
};

const TICKS: u32 = 4;
const TICK: u8 = TICK_FRAMES.to_le_bytes()[0];

/// The blocks in which a ring-down sounds after the one in which it starts.
const RING_DOWN_BLOCKS: u32 = 9;

/// The blocks in which a leaving voice still sounds.
const LEAVING_BLOCKS: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Kit,
    Notes,
    Unison,
    Chops,
}

impl Kind {
    pub(super) const ALL: [Self; 4] = [Self::Kit, Self::Notes, Self::Unison, Self::Chops];
}

/// A note that starts in a block.
#[derive(Clone, Copy, Debug)]
pub(super) struct Start {
    pub(super) frame: u8,
    pub(super) number: u8,
    /// The cost of one voice.
    pub(super) cost: VoiceCost,
}

#[derive(Clone, Copy, Debug)]
struct Sounding {
    cost: VoiceCost,
    /// The first frame, counted from the start of the song.
    start: u32,
    id: u16,
    is_held: bool,
    leaving_blocks: u32,
}

/// An instrument that places its notes with the real [`Voices`] and adds up what its voices
/// cost in each control tick.
#[derive(Debug)]
pub(super) struct Instrument {
    pub(super) kind: Kind,
    voices: Voices,
    sounding: [Option<Sounding>; VOICES],
    limit: u8,
    next_id: u16,
    block: u32,
    ring_down_blocks: u32,
    /// Whether some hits choke others.
    pub(super) has_chokes: bool,
}

impl Instrument {
    pub(super) fn new(kind: Kind) -> Self {
        Self {
            kind,
            voices: Voices::new(),
            sounding: [None; VOICES],
            limit: 4,
            next_id: 0,
            block: 0,
            ring_down_blocks: 0,
            has_chokes: false,
        }
    }

    pub(super) fn sounding(&self) -> usize {
        self.sounding.iter().flatten().count()
    }

    /// Lets fewer or more voices of a synthesizer sound from now on.
    pub(super) fn set_limit(&mut self, limit: u8) {
        if matches!(self.kind, Kind::Kit | Kind::Chops) {
            return;
        }
        self.limit = limit;
        while let Some(voice) = self.voices.surplus_note(limit, |_| 1.0) {
            let sounding = self.sounding[usize::from(voice.number())].as_mut().unwrap();
            sounding.leaving_blocks = LEAVING_BLOCKS;
        }
    }

    /// Releases the oldest key that is down.
    pub(super) fn release_oldest(&mut self) {
        let held = self.sounding.iter().flatten().filter(|voice| voice.is_held);
        let Some(id) = held.min_by_key(|voice| voice.start).map(|voice| voice.id) else {
            return;
        };
        while self.voices.note_off(end(0, id)).is_some() {}
        for voice in self.sounding.iter_mut().flatten() {
            voice.is_held &= voice.id != id;
        }
    }

    /// Frees the voices whose notes have ended.
    pub(super) fn end_released(&mut self) {
        for voice in VoiceIndex::all() {
            let sounding = self.sounding[usize::from(voice.number())];
            if sounding.is_some_and(|sounding| !sounding.is_held) {
                self.free(voice);
            }
        }
    }

    fn free(&mut self, voice: VoiceIndex) {
        self.voices.end_voice(voice);
        self.sounding[usize::from(voice.number())] = None;
    }

    pub(super) fn notes(&self, starts: &[Start]) -> Vec<NewNote> {
        let voices = if self.kind == Kind::Unison {
            self.limit
        } else {
            1
        };
        let notes = starts.iter();
        notes
            .map(|start| new_note(start.frame, start.number, start.cost.times(voices)))
            .collect()
    }

    pub(super) fn load<'a>(&self, fixed: Cycles, notes: &'a [NewNote]) -> TrackLoad<'a> {
        let sharing = match self.kind {
            Kind::Kit => Sharing::Hits,
            Kind::Notes => Sharing::Voices(self.limit),
            Kind::Unison | Kind::Chops => Sharing::Single,
        };
        let mut loads = [None; VOICES];
        for (load, voice) in loads.iter_mut().zip(VoiceIndex::all()) {
            *load = self.sounding[usize::from(voice.number())].map(|sounding| {
                let state = if self.voices.is_leaving(voice) {
                    VoiceState::Leaving
                } else if sounding.is_held {
                    VoiceState::Held
                } else {
                    VoiceState::Released
                };
                let age = self.block * u32::from(BLOCK_FRAMES) - sounding.start;
                let number = self.voices.number(voice).unwrap();
                VoiceLoad::new(age, number, sounding.cost.running(), state)
            });
        }
        let track = if self.ring_down_blocks > 0 {
            TrackLoad::new(sharing, fixed.plus(RING_DOWN_LATER)).with_ring_down()
        } else {
            TrackLoad::new(sharing, fixed)
        };
        let track = if self.has_chokes {
            track.with_chokes()
        } else {
            track
        };
        track.with_voices(loads).with_notes(notes)
    }

    /// Plays what the plan leaves, and returns what the voices and the ring-down cost.
    ///
    /// Of the voices of a synthesizer that the plan ends, the dearest ones sound on until a
    /// new note takes them over.
    pub(super) fn play(&mut self, plan: TrackPlan, starts: &[Start], random: &mut Random) -> u32 {
        let had_ring_down = self.ring_down_blocks > 0;
        self.ring_down_blocks = self.ring_down_blocks.saturating_sub(1);
        let starts: Vec<Start> = (0..)
            .zip(starts)
            .filter(|(place, _)| !plan.skips(*place))
            .map(|(_, start)| *start)
            .collect();

        let mut ended = Vec::new();
        for voice in VoiceIndex::all().filter(|voice| plan.ends(*voice)) {
            let sounding = self.sounding[usize::from(voice.number())].unwrap();
            ended.push(sounding.cost.running().number());
            self.free(voice);
        }
        ended.sort_unstable();
        let takeovers = match self.kind {
            Kind::Notes => ended.len().min(starts.len()),
            Kind::Kit | Kind::Unison | Kind::Chops => 0,
        };
        let mut waiting = ended.split_off(ended.len() - takeovers);
        let mut ring_downs = ended.len();

        let mut cost = 0;
        for tick in 0..TICKS {
            let of_tick = starts
                .iter()
                .filter(|start| u32::from(start.frame / TICK) == tick);
            for start in of_tick {
                waiting.pop();
                ring_downs += self.start(*start, random);
                let voices = if self.kind == Kind::Unison {
                    u32::from(self.limit)
                } else {
                    1
                };
                cost += voices * (start.cost.start().number() - start.cost.running().number());
            }
            let sounding = self.sounding.iter().flatten();
            let running = sounding.map(|sounding| sounding.cost.running().number());
            cost += (running.sum::<u32>() + waiting.iter().sum::<u32>()) / TICKS;
            self.voices.finish_tick();
        }
        for voice in VoiceIndex::all() {
            if let Some(sounding) = &mut self.sounding[usize::from(voice.number())]
                && self.voices.is_leaving(voice)
            {
                sounding.leaving_blocks -= 1;
                if sounding.leaving_blocks == 0 {
                    self.free(voice);
                }
            }
        }
        self.block += 1;
        if had_ring_down {
            cost += RING_DOWN_LATER.number();
        }
        if ring_downs > 0 {
            self.ring_down_blocks = RING_DOWN_BLOCKS;
            let (first, further) = match self.kind {
                Kind::Kit => (KIT_RING_DOWN_FIRST, KIT_RING_DOWN_FURTHER),
                Kind::Notes | Kind::Unison | Kind::Chops => (RING_DOWN_FIRST, RING_DOWN_FURTHER),
            };
            let first = if had_ring_down {
                first.minus(RING_DOWN_LATER)
            } else {
                first
            };
            let further = u32::try_from(ring_downs - 1).unwrap() * further.number();
            cost += first.number() + further;
        }
        cost
    }

    /// Starts a note and returns the number of hits that end in the ring-down.
    fn start(&mut self, start: Start, random: &mut Random) -> usize {
        let loudness: [f32; VOICES] = core::array::from_fn(|_| f32::from(random.byte_below(9)));
        let loudness = |voice: VoiceIndex| loudness[usize::from(voice.number())];
        let mut ring_downs = 0;
        if self.kind == Kind::Kit && self.has_chokes && random.below(2) == 0 {
            let other = VoiceIndex::all().nth(random.below(4) as usize).unwrap();
            if self.voices.number(other).is_some() {
                self.free(other);
                ring_downs += 1;
            }
        }
        let event = note(start.frame, self.next_id, start.number);
        let count = if self.kind == Kind::Unison {
            self.limit
        } else {
            1
        };
        for _ in 0..count {
            let placement = match self.kind {
                Kind::Kit => self.voices.start_hit(event, 4, loudness),
                Kind::Notes | Kind::Unison => self.voices.start_note(event, self.limit, loudness),
                Kind::Chops => self.voices.start_chop(event),
            };
            if let Placement::Started { voice, previous } = placement {
                let is_replaced = self.kind == Kind::Kit && previous != Previous::Nothing;
                ring_downs += usize::from(is_replaced);
                self.sounding[usize::from(voice.number())] = Some(Sounding {
                    cost: start.cost,
                    start: self.block * u32::from(BLOCK_FRAMES) + u32::from(start.frame),
                    id: self.next_id,
                    is_held: true,
                    leaving_blocks: 0,
                });
            }
        }
        self.next_id = self.next_id.wrapping_add(1);
        ring_downs
    }
}

/// Returns up to 5 notes at random frames, whose costs lie far apart.
fn random_starts(random: &mut Random) -> Vec<Start> {
    let mut starts: Vec<Start> = (0..random.below(6))
        .map(|_| {
            let running = 8000 + 4 * random.below(7000);
            let start = running + random.below(20_000);
            Start {
                frame: random.byte_below(BLOCK_FRAMES.into()),
                number: 36 + random.byte_below(6),
                cost: VoiceCost::new(Cycles::new(start), Cycles::new(running)),
            }
        })
        .collect();
    starts.sort_by_key(|start| start.frame);
    starts
}

#[test]
fn an_instrument_never_costs_more_than_its_plan() {
    let mut random = Random::new(77);
    let (mut full, mut tight) = (0, 0);
    for kind in Kind::ALL {
        for seed in 0..40 {
            let mut instrument = Instrument::new(kind);
            instrument.has_chokes = seed % 2 == 0;
            for _ in 0..500 {
                match random.below(12) {
                    0 | 1 => instrument.release_oldest(),
                    2 => instrument.end_released(),
                    3 => instrument.set_limit(1 + random.byte_below(4)),
                    _ => {}
                }
                let starts = random_starts(&mut random);
                let notes = instrument.notes(&starts);
                let load = instrument.load(Cycles::ZERO, &notes);
                let budget = Cycles::new(20_000 + random.below(250_000));
                let plan = plan(&[load], budget);
                let [of_track] = plan.tracks();
                if of_track == TrackPlan::NOTHING {
                    full += 1;
                } else {
                    tight += 1;
                }
                let spent = instrument.play(of_track, &starts, &mut random);
                let planned = plan.cost().number();
                assert!(spent <= planned, "{spent} of {planned}: {load:?} {plan:?}");
            }
        }
    }
    assert!(full > 10_000 && tight > 10_000, "{full} {tight}");
}

#[test]
fn a_hit_number_matters_only_in_a_kit() {
    let cost = VoiceCost::new(Cycles::new(30_000), Cycles::new(30_000));
    let voice = VoiceLoad::new(100, number(38), cost.running(), VoiceState::Held);
    let note = [new_note(0, 38, cost)];
    let count = |sharing| {
        let track = TrackLoad::new(sharing, Cycles::ZERO)
            .with_voices([Some(voice), None, None, None])
            .with_notes(&note);
        let [plan] = plan(&[track], Cycles::new(40_000)).tracks();
        VoiceIndex::all().filter(|voice| plan.ends(*voice)).count()
    };
    assert_eq!(count(Sharing::Hits), 0);
    assert_eq!(count(Sharing::Voices(4)), 1);
}
