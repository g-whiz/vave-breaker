use vave_dsp::Crossfade;
use vave_engine::{
    overload::{Cycles, Sharing, TrackLoad, TrackPlan, plan},
    voices::Previous,
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place, Scope,
    SlotIndex, Source, TICK_FRAMES,
};
use vave_seq::Balance;

use crate::{
    clicks::{LIMIT, WINDOW, click, to_f64},
    model::started,
    random::Random,
};

use super::stage::{Press, Stage, cutoff, down, number, plain, share, up};

const EVENT: u32 = 16_384;
const TICK: usize = TICK_FRAMES as usize;

/// Settings for a low saw through a low-pass that leaves little above its first harmonics.
fn settings() -> Vec<(u8, Norm)> {
    let mut settings = plain();
    settings.extend([
        (number::VOICES, Norm::for_choice(0, 4)),
        (number::CUTOFF, cutoff(40.0)),
        (number::RESONANCE, share((2.0_f64 / 0.5).log2() / 6.321_928)),
    ]);
    settings
}

/// Returns the sound of `presses` in the window around the event.
fn window(presses: &[Press]) -> Vec<f64> {
    let middle = usize::try_from(EVENT).unwrap();
    let sound = Stage::play(&settings(), presses, EVENT + 2048);
    let half = WINDOW / 2;
    let part = &sound[middle - half..middle + half];
    part.iter().map(|sample| f64::from(*sample)).collect()
}

/// Calls `test` with the start of a note for 8 phases of a cycle of 40 and of 55 Hz.
fn for_each_phase(mut test: impl FnMut(u8, u32)) {
    for (number, period) in [(28, 1070), (33, 802)] {
        for step in 0..8 {
            test(number, step * period / 8);
        }
    }
}

#[test]
fn a_release_clicks_no_more_than_the_shortest_one_may() {
    for_each_phase(|number, start| {
        let note = down(start, 0, number, 128);
        let held = window(&[note]);
        let released = window(&[note, up(EVENT, 0)]);
        let click = click(&held, &released);
        assert!(click < LIMIT, "{click} dB for {number} from {start}");
    });
}

#[test]
fn a_takeover_by_a_quieter_note_clicks_no_more_than_a_release() {
    for_each_phase(|number, start| {
        for level in [32, 64, 120] {
            let note = down(start, 0, number, 128);
            let held = window(&[note]);
            let taken = window(&[note, up(EVENT - 1, 0), down(EVENT, 1, number, level)]);
            let click = click(&held, &taken);
            assert!(click < LIMIT, "{click} dB for {number} at {level}");
        }
    });
}

#[test]
fn a_takeover_that_moves_the_voice_to_the_side_clicks_no_more_than_a_release() {
    for_each_phase(|number, start| {
        for is_unison in [false, true] {
            let play = |is_taken: bool| {
                let mut settings = settings();
                settings.push((number::PAN, Norm::HALF));
                if is_unison {
                    settings.extend([
                        (number::UNISON, Norm::ONE),
                        (number::SPREAD, Norm::ONE),
                        (number::VOICES, Norm::for_choice(1, 4)),
                        (number::DETUNE, Norm::ZERO),
                    ]);
                }
                let mut stage = Stage::new(&settings);
                stage.press(&[down(start, 0, number, 128)]);
                stage.run(EVENT - 128);
                if is_taken {
                    stage.note_pan = Balance::new(-64).unwrap();
                    stage.press(&[up(EVENT - 1, 0), down(EVENT, 1, number, 128)]);
                }
                stage.run(EVENT + 2048);
                let middle = usize::try_from(EVENT).unwrap();
                stage.audio.map(|samples| {
                    let part = &samples[middle - WINDOW / 2..middle + WINDOW / 2];
                    part.iter()
                        .map(|sample| f64::from(*sample))
                        .collect::<Vec<_>>()
                })
            };
            let (held, taken) = (play(false), play(true));
            for (held, taken) in held.iter().zip(&taken) {
                let click = click(held, taken);
                assert!(
                    click < LIMIT,
                    "{click} dB for {number}, unison is {is_unison}"
                );
            }
        }
    });
}

#[test]
fn a_voice_that_is_too_many_clicks_no_more_than_a_release() {
    for_each_phase(|number, start| {
        let mut settings = settings();
        settings.push((number::RELEASE, Norm::ONE));
        let play = |is_limited: bool| {
            let mut stage = Stage::new(&settings);
            stage.press(&[down(start, 0, number, 128)]);
            stage.run(EVENT);
            if is_limited {
                stage.synthesizer.limit_voices(0, &mut stage.modulation);
            }
            stage.run(EVENT + 2048);
            let middle = usize::try_from(EVENT).unwrap();
            let part = &stage.audio[0][middle - WINDOW / 2..middle + WINDOW / 2];
            part.iter()
                .map(|sample| f64::from(*sample))
                .collect::<Vec<_>>()
        };
        let click = click(&play(false), &play(true));
        assert!(click < LIMIT, "{click} dB for {number} from {start}");
    });
}

/// The most energy that the ring-down of a dark tone may put between 500 Hz and 2 kHz, in
/// decibels relative to all energy. It is measured and lies above the limit for a release.
const RING_DOWN: f64 = -37.5;

/// Settings for a saw through a low-pass at 120 Hz.
fn dark() -> Vec<(u8, Norm)> {
    let mut settings = plain();
    settings.push((number::CUTOFF, cutoff(120.0)));
    settings
}

/// Returns the plan for a block without new notes that has room for this number of voices.
fn plan_for(stage: &Stage, staying: u32) -> TrackPlan {
    let voices = stage.synthesizer.voice_loads(Cycles::new(30_000));
    let track = TrackLoad::new(Sharing::Voices(4), Cycles::ZERO).with_voices(voices);
    let [plan] = plan(&[track], Cycles::new(30_000 * staying + 25_000)).tracks();
    plan
}

fn follow_plan(stage: &mut Stage, staying: u32) {
    let plan = plan_for(stage, staying);
    stage.synthesizer.follow_plan(plan, &mut stage.modulation);
}

/// Returns the window around `event`, at which a plan leaves this number of voices.
fn window_with_plan(presses: &[Press], event: u32, staying: u32) -> Vec<f64> {
    let mut stage = Stage::new(&dark());
    stage.press(presses);
    window_of(stage, event, staying)
}

fn window_of(mut stage: Stage, event: u32, staying: u32) -> Vec<f64> {
    stage.run(event);
    follow_plan(&mut stage, staying);
    stage.run(event + 1024);
    let end = usize::try_from(event).unwrap() + WINDOW / 2;
    let part = &stage.audio[0][end - WINDOW..end];
    part.iter().map(|sample| f64::from(*sample)).collect()
}

#[test]
fn a_voice_that_a_plan_ends_clicks_far_less_than_a_cut() {
    let (mut worst, mut worst_cut) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for_each_phase(|number, start| {
        let notes = [down(start, 0, number, 128)];
        let held = window_with_plan(&notes, 4096, 4);
        worst = worst.max(click(&held, &window_with_plan(&notes, 4096, 0)));
        let (before, _) = held.split_at(WINDOW / 2);
        let cut: Vec<f64> = before.iter().copied().chain([0.0; WINDOW / 2]).collect();
        worst_cut = worst_cut.max(click(&held, &cut));
    });
    assert!(worst < RING_DOWN, "{worst} dB");
    assert!(worst < worst_cut - 18.0, "{worst} beside {worst_cut} dB");
}

#[test]
fn voices_that_end_together_ring_down_like_each_one_alone() {
    let mut random = Random::new(3);
    for staying in [0, 1, 2, 3].repeat(5) {
        let mut notes: Vec<Press> = (0..4)
            .map(|key| {
                let (start, number) = (random.below(2048), 28 + 9 * key + random.byte_below(9));
                down(start, key, number, 32 + random.byte_below(97))
            })
            .collect();
        notes.sort_by_key(|note| note.frame);
        let together = window_with_plan(&notes, 4096, staying);
        let mut sum = vec![0.0; WINDOW];
        for (place, note) in (0..).zip(&notes) {
            let has_ended = place < 4 - staying;
            let alone = window_with_plan(&[*note], 4096, u32::from(!has_ended));
            for (sum, sample) in sum.iter_mut().zip(alone) {
                *sum += sample;
            }
        }
        for (sample, sum) in together.iter().zip(sum) {
            assert!((sample - sum).abs() < 1e-5, "{sample} and not {sum}");
        }
    }
}

/// The samples of the voice before the takeover belong to another gain than those after it.
#[test]
fn a_voice_that_ends_shortly_after_a_takeover_clicks_no_more() {
    let mut worst = f64::NEG_INFINITY;
    for_each_phase(|number, start| {
        for frames in [10, 20, 40, 60] {
            let mut notes = vec![down(start, 0, number, 128)];
            notes.extend((1..4).map(|key| down(start, key, number + 21 + 3 * key, 1)));
            let taken = 4096 - frames;
            notes.extend([up(taken - 1, 0), down(taken, 4, number, 16)]);
            let mut stage = Stage::new(&dark());
            stage.press(&notes);
            stage.run(4096);
            assert_eq!(
                stage.placements.last(),
                Some(&started(0, Previous::Sounding))
            );
            let held = window_with_plan(&notes, 4096, 4);
            worst = worst.max(click(&held, &window_with_plan(&notes, 4096, 0)));
        }
    });
    assert!(worst < RING_DOWN, "{worst} dB");
}

/// Plays a note from frame `start` on, which a plan ends at 8192 if `is_short`. If `has_first`,
/// a plan has ended another note on the same voice before. Returns the sound from `start` on.
fn second_note(
    settings: &[(u8, Norm)],
    changes: &[PatchChange],
    start: u32,
    is_short: bool,
    has_first: bool,
) -> Vec<f32> {
    let mut stage = Stage::new(settings);
    for change in changes {
        stage.apply(*change);
    }
    if has_first {
        stage.press(&[down(0, 0, 28, 128)]);
    }
    stage.run(4096);
    follow_plan(&mut stage, 0);
    stage.press(&[down(start, 1, 33, 128)]);
    stage.run(8192);
    let last = stage.placements.last();
    assert_eq!(last, Some(&started(0, Previous::Nothing)));
    if is_short {
        follow_plan(&mut stage, 0);
    }
    stage.run(12_288);
    stage.audio[0][usize::try_from(start).unwrap()..].to_vec()
}

/// A pulse rises evenly at its start, so the ring-down does not take it for a bright sound,
/// for which the samples before would hardly matter.
#[test]
fn a_voice_that_has_just_started_rings_down_without_the_note_before_it() {
    let mut settings = plain();
    settings.push((number::FIRST_SHAPE, Norm::for_choice(1, 2)));
    for start in (8160..8192).step_by(4) {
        let play = |has_first| second_note(&settings, &[], start, true, has_first);
        assert_eq!(play(true), play(false), "a start at {start}");
    }
}

/// An envelope starts from the level that it has on a voice that still sounds.
#[test]
fn a_voice_that_a_plan_ends_is_free_for_its_modulators_too() {
    let slot = SlotIndex::new(0).unwrap();
    let envelope = Modulator::new(ModulatorKind::Envelope, Scope::Voice);
    let stage = Stage::new(&plain());
    let patch = stage.modulation.patch();
    let cutoff = patch.parameter(Place::Instrument, number::CUTOFF).unwrap();
    let connection = Connection::new(Source::Slot(slot), cutoff, Amount::new(16_384).unwrap());
    let changes = [
        PatchChange::Slot(slot, Some(envelope)),
        PatchChange::Connection(ConnectionIndex::new(0).unwrap(), Some(connection)),
    ];
    let mut settings = plain();
    settings.push((number::CUTOFF, share(0.3)));
    let play = |count, has_first| second_note(&settings, &changes[..count], 8184, false, has_first);
    assert_ne!(play(2, false), play(1, false), "the envelope has no effect");
    assert_eq!(play(2, true), play(2, false));
}

/// The harmonics of the saw differ in each output of the filter, so the energy between
/// 500 Hz and 2 kHz also changes without a click. The test compares samples instead.
#[test]
fn a_change_of_the_filter_during_a_note_is_a_crossfade() {
    const START: usize = 8192;
    let play = |old: u8, new: u8| {
        let mut settings = settings();
        settings.push((number::FILTER, Norm::for_choice(old, 3)));
        let mut stage = Stage::new(&settings);
        stage.press(&[down(0, 0, 33, 128)]);
        stage.run(8192);
        stage.set(number::FILTER, Norm::for_choice(new, 3));
        stage.run(8192 + 512);
        stage.audio[0].clone()
    };
    for (old, new) in [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)] {
        let (before, after, changed) = (play(old, old), play(new, new), play(old, new));
        let mut fade = Crossfade::new();
        for start in (START..START + 512).step_by(TICK) {
            let tick =
                |sound: &[f32]| -> [f32; TICK] { sound[start..start + TICK].try_into().unwrap() };
            let mut wanted = tick(&after);
            fade.process(&[tick(&before); 2], &mut wanted, &mut [0.0; TICK]);
            for (sample, wanted) in tick(&changed).iter().zip(wanted) {
                assert!((sample - wanted).abs() < 1e-5, "{sample} and not {wanted}");
            }
        }
    }
}

#[test]
fn a_linear_fade_over_a_tick_fails_the_limit() {
    let mut worst = f64::NEG_INFINITY;
    for_each_phase(|number, start| {
        let held = window(&[down(start, 0, number, 128)]);
        let mut faded = held.clone();
        for (passed, sample) in faded[WINDOW / 2..].iter_mut().enumerate() {
            *sample *= (1.0 - to_f64(passed + 1) / 32.0).max(0.0);
        }
        worst = worst.max(click(&held, &faded));
    });
    assert!(worst > LIMIT + 10.0, "{worst} dB");
}

#[test]
fn a_note_starts_and_a_takeover_goes_on_without_a_jump() {
    let largest_step = |samples: &[f32]| {
        let steps = samples.windows(2).map(|pair| (pair[1] - pair[0]).abs());
        steps.fold(0.0, f32::max)
    };
    let held = Stage::play(&settings(), &[down(0, 0, 40, 128)], 8192);
    assert!(held[..2].iter().all(|sample| sample.abs() < 1e-4));
    let usual = largest_step(&held[4096..]);
    for (number, level) in [(40, 128), (40, 9), (52, 30), (28, 128)] {
        let presses = [
            down(0, 0, 40, 128),
            up(6000, 0),
            down(6011, 1, number, level),
        ];
        let sound = Stage::play(&settings(), &presses, 8192);
        let step = largest_step(&sound[5990..6100]);
        assert!(step < 1.5 * usual, "{step} beside {usual}");
    }
}
