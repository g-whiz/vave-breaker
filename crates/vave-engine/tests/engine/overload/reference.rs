use core::cmp::Reverse;
use vave_engine::overload::{
    CorePlan, Cycles, NewNote, Sharing, TrackLoad, TrackPlan, VoiceLoad, VoiceState,
    costs::{
        DECISION, DECISION_NOTE, EXACT_SUM, KIT_RING_DOWN_FIRST, KIT_RING_DOWN_FURTHER,
        RING_DOWN_FIRST, RING_DOWN_FURTHER, RING_DOWN_LATER, VoiceCost,
    },
    plan,
};
use vave_mod::VOICES;

use super::{ended, new_note, number, skipped};
use crate::random::Random;

const TRACKS: usize = 2;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Voice {
    pub(crate) age: u32,
    pub(crate) cost: u32,
    pub(crate) hit: u8,
    pub(crate) state: VoiceState,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Note {
    pub(crate) frame: u8,
    /// What the start adds to the running cost.
    pub(crate) start: u32,
    pub(crate) cost: u32,
    pub(crate) hit: u8,
}

/// A track in plain numbers.
#[derive(Clone, Debug)]
pub(crate) struct Track {
    pub(crate) sharing: Sharing,
    pub(crate) fixed: u32,
    pub(crate) has_ring_down: bool,
    pub(crate) has_chokes: bool,
    pub(crate) voices: [Option<Voice>; VOICES],
    pub(crate) notes: Vec<Note>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Voice(usize),
    Note(usize),
}

impl Track {
    fn random(random: &mut Random) -> Self {
        let sharing = match random.below(5) {
            0 | 1 => Sharing::Hits,
            2 | 3 => Sharing::Voices(random.byte_below(6)),
            _ => Sharing::Single,
        };
        let states = [
            VoiceState::Held,
            VoiceState::Held,
            VoiceState::Released,
            VoiceState::Leaving,
        ];
        let largest = [2, 1000, 40_000][random.below(3) as usize];
        let voices = core::array::from_fn(|_| {
            (random.below(3) > 0).then(|| Voice {
                age: random.below(6),
                cost: random.below(largest),
                hit: random.byte_below(5),
                state: states[random.below(4) as usize],
            })
        });
        let mut notes: Vec<Note> = (0..random.below(4))
            .map(|_| Note {
                frame: random.byte_below(4),
                start: random.below(5000),
                cost: random.below(largest),
                hit: random.byte_below(5),
            })
            .collect();
        notes.sort_by_key(|note| note.frame);
        Self {
            sharing,
            fixed: random.below(3000),
            has_ring_down: random.below(3) == 0,
            has_chokes: random.below(3) == 0,
            voices,
            notes,
        }
    }

    pub(crate) fn items(&self) -> Vec<Item> {
        let voices = (0..VOICES).filter(|place| self.voices[*place].is_some());
        let voices = voices.map(Item::Voice);
        voices
            .chain((0..self.notes.len()).map(Item::Note))
            .collect()
    }

    fn first_end(&self) -> u32 {
        let first = match self.sharing {
            Sharing::Hits => KIT_RING_DOWN_FIRST,
            Sharing::Voices(_) | Sharing::Single => RING_DOWN_FIRST,
        };
        if self.has_ring_down {
            first.minus(RING_DOWN_LATER).number()
        } else {
            first.number()
        }
    }

    fn further_end(&self) -> u32 {
        match self.sharing {
            Sharing::Hits => KIT_RING_DOWN_FURTHER.number(),
            Sharing::Voices(_) | Sharing::Single => RING_DOWN_FURTHER.number(),
        }
    }

    /// Returns the least that a voice counts for.
    fn least(&self) -> u32 {
        self.first_end().max(self.further_end())
    }

    /// Returns what the track costs if it keeps some of its voices and notes.
    ///
    /// The members of a group sound one after another, so only the dearest one counts. Leaving
    /// voices of [`Sharing::Single`] sound beside a new note.
    pub(crate) fn cost(&self, kept: &[Item]) -> u32 {
        let counted = |voice: Voice| voice.cost.max(self.least());
        let voices = || self.voices.iter().flatten();
        let is_staying = |voice: &&Voice| voice.state != VoiceState::Leaving;
        let floor = match self.sharing {
            Sharing::Single => {
                let staying = voices().filter(is_staying);
                staying.map(|voice| counted(*voice)).sum()
            }
            Sharing::Hits => 0,
            Sharing::Voices(_) => voices().map(|voice| counted(*voice)).max().unwrap_or(0),
        };
        let old = voices().count();
        let new = kept.iter().filter(|item| matches!(item, Item::Note(_)));
        let new = new.count();
        let gone = old - (kept.len() - new);
        let kept_leaving = kept.iter().filter(|item| match item {
            Item::Voice(place) => self.voices[*place].unwrap().state == VoiceState::Leaving,
            Item::Note(_) => false,
        });
        let leaving = voices().filter(|voice| !is_staying(voice)).count();
        let gone_leaving = leaving - kept_leaving.count();
        let starts = kept.iter().map(|item| match item {
            Item::Note(place) => self.notes[*place].start,
            Item::Voice(_) => 0,
        });

        let mut groups: Vec<((bool, usize), u32)> = Vec::new();
        for (place, item) in kept.iter().enumerate() {
            let (cost, hit, may_give_way) = match *item {
                Item::Voice(voice) => {
                    let voice = self.voices[voice].unwrap();
                    (
                        counted(voice),
                        voice.hit,
                        voice.state != VoiceState::Leaving,
                    )
                }
                Item::Note(note) => {
                    let note = self.notes[note];
                    (note.cost.max(floor), note.hit, true)
                }
            };
            let key = match self.sharing {
                Sharing::Hits if new > 0 && may_give_way => (true, usize::from(hit)),
                Sharing::Single if new > 0 && may_give_way => (true, 0),
                Sharing::Hits | Sharing::Single | Sharing::Voices(_) => (false, place),
            };
            match groups.iter_mut().find(|(other, _)| *other == key) {
                Some((_, dearest)) => *dearest = cost.max(*dearest),
                None => groups.push((key, cost)),
            }
        }
        let mut costs: Vec<u32> = groups.into_iter().map(|(_, cost)| cost).collect();
        costs.sort_unstable_by_key(|cost| Reverse(*cost));
        let limit = match self.sharing {
            Sharing::Voices(limit) => old.max(usize::from(limit.clamp(1, 4))),
            Sharing::Hits | Sharing::Single => VOICES,
        };
        costs.truncate(limit);
        let ring_downs = match self.sharing {
            Sharing::Hits if new > 0 && (self.has_chokes || leaving > 0) => old + new - 1,
            Sharing::Hits if new > 0 => old + new - costs.len(),
            Sharing::Voices(_) => gone.saturating_sub(new),
            Sharing::Single if new > 0 => gone_leaving,
            Sharing::Hits | Sharing::Single => gone,
        };
        let ends = match u32::try_from(ring_downs).unwrap() {
            0 => 0,
            count => self.first_end() + (count - 1) * self.further_end(),
        };
        self.fixed + costs.iter().chain(&[ends]).sum::<u32>() + starts.sum::<u32>()
    }

    /// Returns the voice that goes last if no note starts.
    fn protected(&self) -> Option<Item> {
        if !self.notes.is_empty() {
            return None;
        }
        let newest = |state| {
            let voices = self.voices.iter().enumerate();
            voices
                .filter_map(|(place, voice)| Some((place, (*voice)?)))
                .filter(|(_, voice)| voice.state == state)
                .min_by_key(|(place, voice)| (voice.age, Reverse(*place)))
        };
        let place = newest(VoiceState::Held).or_else(|| newest(VoiceState::Released));
        place.map(|(place, _)| Item::Voice(place))
    }

    fn is_last_note(&self, item: Item) -> bool {
        self.notes
            .len()
            .checked_sub(1)
            .is_some_and(|last| item == Item::Note(last))
    }
}

/// Returns all voices and notes in the order in which they are worth keeping.
fn by_worth(tracks: &[Track; TRACKS]) -> Vec<(usize, Item)> {
    let items = tracks.iter().enumerate();
    let mut items: Vec<(usize, Item)> = items
        .flat_map(|(track, load)| load.items().into_iter().map(move |item| (track, item)))
        .collect();
    items.sort_by_key(|(track, item)| {
        let load = &tracks[*track];
        let (time, place) = match *item {
            Item::Voice(place) => (-i64::from(load.voices[place].unwrap().age) - 1, place),
            Item::Note(place) => (load.notes[place].frame.into(), place),
        };
        let class = if load.is_last_note(*item) {
            0
        } else if load.protected() == Some(*item) {
            1
        } else {
            2
        };
        (class, Reverse(time), Reverse(*track), Reverse(place))
    });
    items
}

fn cost_of(tracks: &[Track; TRACKS], kept: &[(usize, Item)]) -> u32 {
    let costs = tracks.iter().enumerate().map(|(place, track)| {
        let kept = kept.iter().filter(|(owner, _)| *owner == place);
        let kept: Vec<Item> = kept.map(|(_, item)| *item).collect();
        track.cost(&kept)
    });
    costs.sum()
}

/// Tries every choice, and returns the one that keeps what is worth the most.
fn best_choice(tracks: &[Track; TRACKS], budget: u32) -> Vec<(usize, Item)> {
    let items = by_worth(tracks);
    let count = u32::try_from(items.len()).unwrap();
    let choice = |set: u32| -> Vec<(usize, Item)> {
        let places = (0..count).zip(&items);
        let kept = places.filter(|(place, _)| set >> (count - 1 - place) & 1 == 1);
        kept.map(|(_, item)| *item).collect()
    };
    let starts_a_note_on_each_track = |kept: &[(usize, Item)]| {
        let mut last = items
            .iter()
            .filter(|(track, item)| tracks[*track].is_last_note(*item));
        last.all(|item| kept.contains(item))
    };
    let choices: Vec<(u32, u32)> = (0..1 << count)
        .map(|set| (set, choice(set)))
        .filter(|(_, kept)| starts_a_note_on_each_track(kept))
        .map(|(set, kept)| (set, cost_of(tracks, &kept)))
        .collect();
    let least = choices.iter().map(|(_, cost)| *cost).min().unwrap();
    let fitting = choices
        .iter()
        .filter(|(_, cost)| *cost <= budget.max(least));
    choice(fitting.map(|(set, _)| *set).max().unwrap())
}

/// Returns what a plan costs that adds up this track exactly.
fn exact_sum(track: &Track) -> u32 {
    let costs = track.voices.iter().flatten();
    let costs: Vec<u32> = costs.map(|voice| voice.cost.max(track.least())).collect();
    let floor = costs.iter().copied().max().unwrap_or(0);
    let mut all = costs
        .into_iter()
        .chain(track.notes.iter().map(|note| note.cost.max(floor)));
    let first = all.next();
    let is_equal = all.all(|cost| Some(cost) == first);
    let is_simple = match track.sharing {
        Sharing::Hits => track.notes.is_empty(),
        Sharing::Voices(_) => track.notes.is_empty() || is_equal,
        Sharing::Single => true,
    };
    if is_simple {
        0
    } else {
        EXACT_SUM.number() + of_notes(track)
    }
}

fn of_notes(track: &Track) -> u32 {
    u32::try_from(track.notes.len()).unwrap() * DECISION_NOTE.number()
}

fn plan_of(tracks: &[Track; TRACKS], budget: u32) -> CorePlan<TRACKS> {
    let notes = tracks.each_ref().map(|track| -> Vec<NewNote> {
        let notes = track.notes.iter();
        notes
            .map(|note| {
                let start = Cycles::new(note.cost + note.start);
                let cost = VoiceCost::new(start, Cycles::new(note.cost));
                new_note(note.frame, note.hit, cost)
            })
            .collect()
    });
    let loads = core::array::from_fn(|place| {
        let track: &Track = &tracks[place];
        let voices = track.voices.map(|voice| {
            let voice = voice?;
            let cost = Cycles::new(voice.cost);
            Some(VoiceLoad::new(
                voice.age,
                number(voice.hit),
                cost,
                voice.state,
            ))
        });
        let load = TrackLoad::new(track.sharing, Cycles::new(track.fixed))
            .with_voices(voices)
            .with_notes(&notes[place]);
        let load = if track.has_chokes {
            load.with_chokes()
        } else {
            load
        };
        if track.has_ring_down {
            load.with_ring_down()
        } else {
            load
        }
    });
    let budget = Cycles::new(budget);
    let first = plan(&loads, budget);
    assert_eq!(first, plan(&loads, budget), "the same input");
    first
}

fn kept_by(tracks: &[Track; TRACKS], plans: [TrackPlan; TRACKS]) -> Vec<(usize, Item)> {
    let items = by_worth(tracks).into_iter();
    items
        .filter(|(track, item)| match *item {
            Item::Voice(place) => !ended(plans[*track]).contains(&u8::try_from(place).unwrap()),
            Item::Note(place) => !skipped(plans[*track]).contains(&place),
        })
        .collect()
}

#[test]
fn the_plan_is_the_best_of_all_choices() {
    let mut random = Random::new(4711);
    let (mut full, mut tight, mut over) = (0, 0, 0);
    while tight < 1000 || over < 100 {
        let tracks = [Track::random(&mut random), Track::random(&mut random)];
        let items = by_worth(&tracks);
        if items.len() > 10 {
            continue;
        }
        let whole = cost_of(&tracks, &items);
        let budget = random.below(whole + 2000);
        let plan = plan_of(&tracks, budget);
        let planned = plan.cost().number();
        let kept = kept_by(&tracks, plan.tracks());
        check_voices_that_do_not_exist(&tracks, plan.tracks());
        let spent = cost_of(&tracks, &kept);
        let sums: u32 = tracks.iter().map(exact_sum).sum();
        if planned <= budget && kept == items {
            full += 1;
            assert!((whole..=budget).contains(&planned), "{planned} for {whole}");
            continue;
        }

        assert!(whole + sums > budget, "{budget}: {tracks:?}");
        let decision = DECISION.number() + sums + tracks.iter().map(of_notes).sum::<u32>();
        let budget = budget.saturating_sub(decision);
        assert_eq!(planned, spent + decision, "{tracks:?}");
        assert_eq!(kept, best_choice(&tracks, budget), "{budget}: {tracks:?}");
        if spent <= budget {
            tight += 1;
            check_that_each_loss_was_needed(&tracks, &kept, budget);
        } else {
            over += 1;
            check_that_only_last_notes_cost(&tracks, &kept, spent);
        }
    }
    assert!(full > 40, "{full}");
}

fn check_voices_that_do_not_exist(tracks: &[Track; TRACKS], plans: [TrackPlan; TRACKS]) {
    for (track, plan) in tracks.iter().zip(plans) {
        for voice in ended(plan) {
            assert!(track.voices[usize::from(voice)].is_some());
        }
        assert!(skipped(plan).iter().all(|place| *place < track.notes.len()));
    }
}

/// Nothing that went would still fit. A voice that is the last one of its track goes only
/// if it does not fit beside those that are worth more than it.
fn check_that_each_loss_was_needed(tracks: &[Track; TRACKS], kept: &[(usize, Item)], budget: u32) {
    let items = by_worth(tracks);
    for lost in items.iter().filter(|item| !kept.contains(item)) {
        let with_it: Vec<_> = kept.iter().chain([lost]).copied().collect();
        assert!(cost_of(tracks, &with_it) > budget, "{lost:?}: {tracks:?}");
        if tracks[lost.0].protected() == Some(lost.1) {
            let before = items.iter().take_while(|item| *item != lost);
            let mut alone: Vec<_> = before.filter(|item| kept.contains(item)).copied().collect();
            assert!(alone.iter().all(|(track, item)| {
                tracks[*track].is_last_note(*item) || tracks[*track].protected() == Some(*item)
            }));
            alone.push(*lost);
            assert!(cost_of(tracks, &alone) > budget, "{lost:?}: {tracks:?}");
        }
    }
}

/// Above the budget, the last new note of each track costs as much alone.
fn check_that_only_last_notes_cost(tracks: &[Track; TRACKS], kept: &[(usize, Item)], spent: u32) {
    let last = kept
        .iter()
        .filter(|(track, item)| tracks[*track].is_last_note(*item));
    let last: Vec<_> = last.copied().collect();
    assert_eq!(cost_of(tracks, &last), spent, "{tracks:?}");
}
