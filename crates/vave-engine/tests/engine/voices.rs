use vave_dsp::{FadeOut, StereoGain, decoder::Speed, three_bit::Decoder};
use vave_engine::{
    Recording, SOUNDING_HITS, SYNTHESIZER_VOICES, SampleFormat,
    chops::Chop,
    voices::{Placement, Previous, Tail, Voices},
};
use vave_mod::{TICK_FRAMES, VOICES, VoiceIndex};
use vave_seq::TICKS;

use crate::{
    model::{Model, Rule, end, note, silent_note, started, surplus, voice},
    random::Random,
};

const HITS: u8 = SOUNDING_HITS.to_le_bytes()[0];
const NOTES: u8 = SYNTHESIZER_VOICES.to_le_bytes()[0];
const EVEN: [f32; VOICES] = [1.0; VOICES];

/// Returns the first frame of a tick of a block.
fn first_frame(tick: u32) -> u8 {
    let ticks = u32::try_from(TICKS).unwrap();
    u8::try_from(tick % ticks * u32::from(TICK_FRAMES)).unwrap()
}

fn finish_ticks(voices: &mut Voices, count: u32) {
    for _ in 0..count {
        voices.finish_tick();
    }
}

#[test]
fn random_notes_get_the_voices_of_the_plain_rules() {
    for rule in Rule::ALL {
        for seed in 0..40 {
            check_random_notes(rule, seed);
        }
    }
}

fn check_random_notes(rule: Rule, seed: u32) {
    let mut random = Random::new(7919 * seed + 1);
    let (mut voices, mut model) = (Voices::new(), Model::default());
    let (mut notes, mut ended, mut lost) = (0, 0, 0);
    let mut stale = vec![0];
    for tick in 0..1500 {
        let limit = if seed.is_multiple_of(2) {
            HITS
        } else {
            1 + random.byte_below(HITS.into())
        };
        let loudness = core::array::from_fn(|_| f32::from(random.byte_below(3)));
        let mut offsets: Vec<u8> = (0..random.below(6))
            .map(|_| random.byte_below(TICK_FRAMES.into()))
            .collect();
        offsets.sort_unstable();
        if !matches!(rule, Rule::Chops) && random.below(3) == 0 {
            loop {
                let voice = surplus(rule, &mut voices, limit, loudness);
                assert_eq!(voice, model.surplus(rule, limit.into(), loudness));
                model.assert_matches(&voices);
                if voice.is_none() {
                    break;
                }
            }
            assert!(model.staying() <= limit.into());
        }
        for offset in offsets {
            let frame = first_frame(tick) + offset;
            if random.below(5) < 2 {
                let ids = if random.below(4) == 0 {
                    stale.clone()
                } else {
                    model.held()
                };
                let count = u32::try_from(ids.len()).unwrap().max(1);
                if let Some(id) = ids.get(usize::from(random.byte_below(count))) {
                    let end = end(frame, *id);
                    assert_eq!(voices.note_off(end), model.note_off(end));
                    stale = vec![*id];
                }
            } else {
                let id = (0..=u16::MAX)
                    .find(|id| !model.held().contains(id))
                    .unwrap();
                let number = random.byte_below(12);
                let start = if random.below(20) == 0 {
                    silent_note(frame, id, number)
                } else {
                    notes += 1;
                    note(frame, id, number)
                };
                let placement = rule.start(&mut voices, start, limit, loudness);
                assert_eq!(placement, model.start(rule, start, limit.into(), loudness));
                lost += u32::from(placement.has_lost_note());
            }
            model.assert_matches(&voices);
        }
        for index in VoiceIndex::all() {
            if random.below(40) == 0 {
                voices.end_voice(index);
                ended += u32::from(model.end_voice(index));
            }
        }
        model.assert_matches(&voices);
        voices.finish_tick();
        model.finish_tick();
    }
    let sounding = u32::try_from(model.sounding()).unwrap();
    assert_eq!(lost, model.lost);
    assert_eq!(notes, sounding + ended + lost + model.replaced);
}

/// A held note of 65,536 frames lasts for 1.5 seconds.
#[test]
fn each_voice_counts_its_age_far_beyond_65535_frames() {
    let mut voices = Voices::new();
    voices.start_hit(note(5, 0, 0), HITS, |_| 1.0);
    finish_ticks(&mut voices, 1000);
    voices.start_hit(note(first_frame(1000) + 20, 1, 1), HITS, |_| 1.0);
    let ages = |voices: &Voices| [0, 1].map(|index| voices.age(voice(index)));
    for ticks in [2000, 4000] {
        finish_ticks(&mut voices, ticks);
        let frames = 32 * if ticks == 2000 { 3000 } else { 7000 };
        let expected = [frames - 5, frames - 32_000 - 20].map(Some);
        assert_eq!(ages(&voices), expected);
    }
}

#[test]
fn of_more_hits_in_one_frame_than_voices_one_gives_way_and_is_lost() {
    let mut voices = Voices::new();
    let unknown = |voice: VoiceIndex| -> f32 { panic!("{voice:?} has no loudness yet") };
    for number in 0..HITS {
        let placement = voices.start_hit(note(9, number.into(), number), HITS, unknown);
        assert_eq!(placement, started(number, Previous::Nothing));
        assert!(!placement.has_lost_note());
    }
    let placement = voices.start_hit(note(9, 90, 90), HITS, unknown);
    assert_eq!(placement, started(0, Previous::Unstarted));
    assert!(placement.has_lost_note());
}

#[test]
fn a_hit_that_was_just_placed_outlasts_every_hit_that_already_sounds() {
    let mut voices = Voices::new();
    for number in 0..HITS {
        voices.start_hit(note(0, number.into(), number), HITS, |_| 1.0);
    }
    voices.finish_tick();
    let mut placed = Vec::new();
    for number in 20..20 + HITS {
        let placement = voices.start_hit(note(0, number.into(), number), HITS, |voice| {
            assert!(!placed.contains(&voice), "{voice:?} has not started");
            if voice.number() == 2 { 0.1 } else { 1.0 }
        });
        let Placement::Started { voice, previous } = placement else {
            panic!("{number} was dropped");
        };
        assert_eq!(previous, Previous::Sounding);
        placed.push(voice);
    }
    assert_eq!(placed[0], voice(2));
}

#[test]
fn a_repeated_hit_replaces_itself_while_other_voices_are_free() {
    let mut voices = Voices::new();
    voices.start_hit(note(0, 0, 5), HITS, |_| 1.0);
    voices.start_hit(note(0, 1, 6), HITS, |_| 0.0);
    voices.finish_tick();
    let placement = voices.start_hit(note(40, 2, 5), HITS, |_| 1.0);
    assert_eq!(placement, started(0, Previous::Sounding));
    assert!(!placement.has_lost_note());
}

#[test]
fn a_note_takes_over_a_released_voice_before_a_quieter_held_one() {
    let mut voices = Voices::new();
    for number in 0..NOTES {
        voices.start_note(note(0, number.into(), number), NOTES, |_| 1.0);
    }
    voices.finish_tick();
    assert_eq!(voices.note_off(end(33, 1)), Some(voice(1)));
    let loudness = core::array::from_fn(|place| if place == 1 { 1.0 } else { 0.0 });
    let placement = Rule::Notes.start(&mut voices, note(35, 50, 50), NOTES, loudness);
    assert_eq!(placement, started(1, Previous::Sounding));
    let frames = voices.frames(voice(1));
    let tick_frame = |frame| Some(frame % TICK_FRAMES);
    assert_eq!(frames.previous_end(), tick_frame(33));
    assert_eq!((frames.start(), frames.end()), (tick_frame(35), None));

    let placement = Rule::Notes.start(&mut voices, note(35, 51, 51), NOTES, loudness);
    assert_eq!(placement, started(0, Previous::Sounding));
}

#[test]
fn a_note_is_lost_when_every_voice_starts_in_the_same_tick() {
    let mut voices = Voices::new();
    for number in 0..NOTES {
        voices.start_note(note(0, number.into(), number), NOTES, |_| 1.0);
    }
    voices.note_off(end(3, 0));
    let placement = voices.start_note(note(4, 90, 90), NOTES, |_| 1.0);
    assert_eq!(placement, Placement::Dropped);
    assert!(placement.has_lost_note());
}

#[test]
fn an_end_finds_no_voice_after_its_note_was_dropped_replaced_or_ended() {
    let mut voices = Voices::new();
    voices.start_hit(note(0, 1, 5), HITS, |_| 1.0);
    voices.start_hit(note(0, 2, 5), HITS, |_| 1.0);
    assert_eq!(voices.note_off(end(1, 1)), None);
    assert_eq!(voices.note_off(end(1, 2)), Some(voice(0)));
    assert_eq!(voices.note_off(end(1, 2)), None);
    voices.start_hit(note(2, 3, 6), HITS, |_| 1.0);
    voices.end_voice(voice(1));
    assert_eq!(voices.note_off(end(3, 3)), None);
}

#[test]
fn a_silent_note_leaves_every_voice_as_it_is() {
    for rule in Rule::ALL {
        let mut voices = Voices::new();
        rule.start(&mut voices, note(0, 0, 5), 1, EVEN);
        finish_ticks(&mut voices, 20);
        let placement = rule.start(&mut voices, silent_note(0, 1, 5), 1, EVEN);
        assert_eq!(placement, Placement::Silent);
        assert!(!placement.has_lost_note());
        assert_eq!(voices.frames(voice(0)).start(), None);
        assert_eq!(voices.note_off(end(1, 0)), Some(voice(0)));
    }
}

#[test]
fn without_any_voice_a_note_is_dropped() {
    let mut voices = Voices::new();
    for rule in [Rule::Hits, Rule::Notes] {
        let placement = rule.start(&mut voices, note(0, 0, 5), 0, EVEN);
        assert_eq!(placement, Placement::Dropped);
    }
}

#[test]
fn a_loudness_that_is_no_number_does_not_stop_the_choice() {
    let mut voices = Voices::new();
    for number in 0..HITS {
        voices.start_hit(note(0, number.into(), number), HITS, |_| 1.0);
    }
    voices.finish_tick();
    let placement = voices.start_hit(note(0, 90, 90), HITS, |_| f32::NAN);
    assert_eq!(placement, started(0, Previous::Sounding));
}

#[test]
fn a_chop_is_replaced_from_one_fade_length_after_its_start_on() {
    let fade = u32::try_from(FadeOut::FRAMES).unwrap();
    let tick = u32::from(TICK_FRAMES);
    for start in 0..tick {
        for (distance, is_dropped) in [(1, true), (fade - 1, true), (fade, false)] {
            let mut voices = Voices::new();
            voices.start_chop(note(u8::try_from(start).unwrap(), 0, 0));
            let second = start + distance;
            finish_ticks(&mut voices, second / tick);
            let frame = u8::try_from(second % tick).unwrap();
            let expected = if is_dropped {
                Placement::Dropped
            } else {
                started(0, Previous::Sounding)
            };
            let placement = voices.start_chop(note(frame, 1, 1));
            assert_eq!(placement, expected, "{start} and {distance}");
        }
    }
}

#[test]
fn a_chop_can_be_replaced_however_long_it_has_sounded() {
    let mut voices = Voices::new();
    voices.start_chop(note(0, 0, 0));
    let ticks = u32::try_from(FadeOut::FRAMES).unwrap() / u32::from(TICK_FRAMES);
    finish_ticks(&mut voices, ticks);
    for _ in 0..5000 {
        let placement = voices.clone().start_chop(note(1, 1, 1));
        assert_eq!(placement, started(0, Previous::Sounding));
        voices.finish_tick();
    }
}

/// Plays random chops and returns the numbers of tails and of those that were cut off.
/// `is_late` starts each tail after its tick has been computed.
fn count_tails(is_late: bool) -> (u32, u32) {
    let data = [0; 192];
    let recordings = [Recording::new(SampleFormat::ThreeBit, &data, 44_100.0, 505, 1).unwrap()];
    let decoder = Decoder::new(Speed::new(1.0).unwrap());
    let gain = StereoGain::new(1.0, 1.0);
    let chop = Chop::new(0, 0, Chop::MAX_END).unwrap();
    let mut random = Random::new(3);
    let (mut voices, mut tail) = (Voices::new(), Tail::new());
    let (mut tails, mut cut) = (0, 0);
    for tick in 0..60_000 {
        let mut is_replaced = false;
        if random.below(3) == 0 {
            let frame = first_frame(tick) + random.byte_below(TICK_FRAMES.into());
            let placement = voices.start_chop(note(frame, 0, random.byte_below(16)));
            is_replaced = placement == started(0, Previous::Sounding);
        }
        if is_replaced {
            tails += 1;
            cut += u32::from(tail.is_sounding());
        }
        if is_replaced && !is_late {
            tail.start(chop, decoder.clone(), 1.0, gain.fade_out());
        }
        let mut buffers = [[0.0; TICK_FRAMES as usize]; 2];
        let [left, right] = &mut buffers;
        tail.add(&recordings, left, right);
        if is_replaced && is_late {
            tail.start(chop, decoder.clone(), 1.0, gain.fade_out());
        }
        if random.below(20) == 0 {
            voices.end_voice(voice(0));
        }
        voices.finish_tick();
    }
    (tails, cut)
}

#[test]
fn a_tail_is_cut_off_only_if_it_starts_too_late() {
    let (tails, cut) = count_tails(false);
    assert!(tails > 1000, "{tails}");
    assert_eq!(cut, 0);
    let (tails, cut) = count_tails(true);
    assert!(tails > 1000 && cut > 0, "{cut} of {tails}");
}
