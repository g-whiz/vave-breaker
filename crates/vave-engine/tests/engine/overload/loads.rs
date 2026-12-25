use std::collections::HashSet;

use vave_engine::overload::{
    Budget, Cycles, NewNote, Pressure, Sharing, TrackLoad, VoiceLoad, VoiceState,
    costs::{
        INSERTS_AND_CHANNEL, KIT, KIT_MODULATION, MIXER, PLAIN_KIT_MODULATION,
        PLAIN_SAMPLER_MODULATION, PLAIN_SYNTHESIZER_MODULATION, SAMPLER_MODULATION,
        SYNTHESIZER_MODULATION, VoiceKind,
    },
    plan,
};
use vave_mod::VOICES;

use super::{cycles, ended, just_too_little, new_note, number, skipped};

/// A track whose voices all give way to new ones in one block.
struct Track {
    sharing: Sharing,
    fixed: Cycles,
    kinds: Vec<VoiceKind>,
}

impl Track {
    fn synthesizer(kind: VoiceKind, modulation: Cycles) -> Self {
        Self {
            sharing: Sharing::Voices(4),
            fixed: INSERTS_AND_CHANNEL.plus(modulation),
            kinds: vec![kind; VOICES],
        }
    }

    fn sampler(kind: VoiceKind, modulation: Cycles) -> Self {
        Self {
            sharing: Sharing::Single,
            fixed: INSERTS_AND_CHANNEL.plus(modulation),
            kinds: vec![kind],
        }
    }

    fn kit(cymbal: VoiceKind, snare: VoiceKind, modulation: Cycles) -> Self {
        Self {
            sharing: Sharing::Hits,
            fixed: cycles([INSERTS_AND_CHANNEL, KIT, modulation]),
            kinds: vec![cymbal, snare, snare, snare],
        }
    }

    fn moving_synthesizer() -> Self {
        Self::synthesizer(VoiceKind::Synthesizer, SYNTHESIZER_MODULATION)
    }

    fn plain_synthesizer() -> Self {
        Self::synthesizer(VoiceKind::PlainSynthesizer, PLAIN_SYNTHESIZER_MODULATION)
    }

    fn moving_kit() -> Self {
        Self::kit(VoiceKind::Cymbal, VoiceKind::Snare, KIT_MODULATION)
    }

    /// The numbers of the notes that sound, which a kit repeats.
    fn old_number(&self, place: u8) -> u8 {
        match self.sharing {
            Sharing::Hits => place,
            Sharing::Voices(_) | Sharing::Single => 40 + place,
        }
    }

    fn notes(&self) -> Vec<NewNote> {
        let notes = (0..).zip(&self.kinds);
        notes
            .map(|(place, kind)| new_note(place, place, kind.cost()))
            .collect()
    }

    fn load<'a>(&self, further: Cycles, notes: &'a [NewNote]) -> TrackLoad<'a> {
        let mut voices = [None; VOICES];
        for ((place, voice), kind) in (0_u8..).zip(&mut voices).zip(&self.kinds) {
            let age = 9000 - u32::from(place);
            let number = number(self.old_number(place));
            let cost = kind.cost().running();
            *voice = Some(VoiceLoad::new(age, number, cost, VoiceState::Held));
        }
        TrackLoad::new(self.sharing, self.fixed.plus(further))
            .with_voices(voices)
            .with_notes(notes)
    }
}

/// Returns the cycles that are left without a cut, and how many voices fewer sound at the end
/// of the block with the plan.
fn left_and_lost(tracks: &[Track; 2], further: Cycles, budget: Cycles) -> (i64, usize) {
    let notes = tracks.each_ref().map(Track::notes);
    let loads = [
        tracks[0].load(further, &notes[0]),
        tracks[1].load(Cycles::ZERO, &notes[1]),
    ];
    let plans = plan(&loads, budget).tracks();
    let mut lost = 0;
    for (track, plan) in tracks.iter().zip(plans) {
        let count = track.kinds.len();
        let (ended, skipped) = (ended(plan), skipped(plan));
        let old = (0_u8..).take(count).filter(|place| !ended.contains(place));
        let new = (0_u8..)
            .take(count)
            .filter(|place| !skipped.contains(&usize::from(*place)));
        let old = old.map(|place| track.old_number(place));
        let sounding: HashSet<u8> = old.chain(new).collect();
        lost += count - sounding.len().min(count);
    }
    let needed = i64::from(just_too_little(&loads).number()) + 1;
    (i64::from(budget.number()) - needed, lost)
}

#[test]
fn the_planned_loads_lose_this_many_voices() {
    let cpu0 = Budget::new(Cycles::new(371_000), Cycles::new(20_000)).cycles(Pressure::Zero);
    let cpu1 = Budget::new(Cycles::new(742_000), Cycles::new(38_000)).cycles(Pressure::Zero);
    let plain_chop = Track::sampler(VoiceKind::PlainChop, PLAIN_SAMPLER_MODULATION);
    let moving_chop = Track::sampler(VoiceKind::PlainChop, SAMPLER_MODULATION);
    let fast_chop = Track::sampler(VoiceKind::ReplacingChop, SAMPLER_MODULATION);
    let plain_kit = Track::kit(
        VoiceKind::PlainCymbal,
        VoiceKind::PlainSnare,
        PLAIN_KIT_MODULATION,
    );
    let synthesizer = Track::moving_synthesizer;
    let plain = Track::plain_synthesizer;
    let kit = Track::moving_kit;
    let slow = || [synthesizer(), synthesizer()];
    for (name, first, second, voices) in [
        (
            "busy, usual patch",
            [plain_chop, plain()],
            [plain_kit, plain()],
            [0, 0, 0],
        ),
        (
            "busy",
            [moving_chop, synthesizer()],
            [kit(), synthesizer()],
            [2, 2, 1],
        ),
        (
            "breaks",
            [fast_chop, synthesizer()],
            [kit(), kit()],
            [2, 4, 1],
        ),
        ("slowest", slow(), [kit(), kit()], [5, 4, 4]),
        ("synthesizers", slow(), slow(), [5, 1, 4]),
    ] {
        let lost = [
            left_and_lost(&first, Cycles::ZERO, cpu0),
            left_and_lost(&second, MIXER, cpu1),
            left_and_lost(&first, Cycles::ZERO, cpu0.plus(Cycles::new(36_000))),
        ];
        assert_eq!(lost.map(|(_, lost)| lost), voices, "{name}: {lost:?}");
    }
}
