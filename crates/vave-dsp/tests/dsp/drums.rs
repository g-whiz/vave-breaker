use core::{f64::consts::TAU, ops::Range};
use std::sync::LazyLock;

use vave_dsp::{
    Frequency, TICK_FRAMES,
    drums::{
        Amount, FallTime, Hold, Shift, Sweep,
        clap::{self, BurstDecay, Clap, Spacing},
        kick::{self, Kick},
        metal::{self, LOOP_SAMPLES, Loops, Metal, Oscillators},
        presets::{
            ALL, CLAP_808, COWBELL_808, CYMBAL_808, KICK_808, OPEN_HAT_808, Preset, SNARE_808,
            SNARE_909, Sound,
        },
        snare::{self, Snare},
    },
    fm::Ratio,
};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    range::assert_range,
    spectrum::{Spectrum, amplitude},
    splits::assert_splits_change_nothing_for,
    stability::assert_stays_finite,
};

const TICK: usize = TICK_FRAMES as usize;

/// The longest hit that a preset gives.
const LONGEST: usize = 8 * 44_118;

fn loops() -> Loops<'static> {
    static LOOPS: LazyLock<Loops<'static>> =
        LazyLock::new(|| Loops::new(Box::leak(Box::new([0; LOOP_SAMPLES]))));
    *LOOPS
}

/// One hit of any model, with oscillators of its own.
enum Hit {
    Kick(Kick),
    Snare(Snare),
    Metal(Metal, metal::Kind, Loops<'static>, Oscillators),
    Clap(Clap),
}

impl Hit {
    fn new(sound: Sound, seed: u32) -> Self {
        match sound {
            Sound::Kick(kind, settings) => Self::Kick(Kick::new(kind, seed, settings)),
            Sound::Snare(kind, settings) => Self::Snare(Snare::new(kind, seed, settings)),
            Sound::Clap(kind, settings) => Self::Clap(Clap::new(kind, seed, settings)),
            Sound::Metal(kind, settings) => Self::Metal(
                Metal::new(kind, seed, settings),
                kind,
                loops(),
                Oscillators::new(seed),
            ),
            _ => panic!("the sound has no model"),
        }
    }

    fn set(&mut self, sound: Sound) {
        match (self, sound) {
            (Self::Kick(hit), Sound::Kick(_, settings)) => hit.set(settings),
            (Self::Snare(hit), Sound::Snare(_, settings)) => hit.set(settings),
            (Self::Clap(hit), Sound::Clap(_, settings)) => hit.set(settings),
            (Self::Metal(hit, ..), Sound::Metal(_, settings)) => hit.set(settings),
            _ => panic!("the sound belongs to another model"),
        }
    }

    fn render(&mut self, output: &mut [f32]) {
        match self {
            Self::Kick(hit) => hit.render(output),
            Self::Snare(hit) => hit.render(output),
            Self::Clap(hit) => hit.render(output),
            Self::Metal(hit, kind, loops, oscillators) => {
                let (mut pair, mut all) = (vec![0.0; output.len()], vec![0.0; output.len()]);
                let mut wide = vec![0.0; output.len()];
                oscillators.clone().render_wide(*loops, &mut wide);
                oscillators.render(*loops, &mut pair, &mut all);
                let squares = match kind {
                    metal::Kind::Cowbell => pair,
                    metal::Kind::Cymbal => wide,
                    _ => all,
                };
                hit.render(&squares, output);
            }
        }
    }

    fn level(&self) -> f32 {
        match self {
            Self::Kick(hit) => hit.level(),
            Self::Snare(hit) => hit.level(),
            Self::Clap(hit) => hit.level(),
            Self::Metal(hit, ..) => hit.level(),
        }
    }

    fn is_finished(&self) -> bool {
        match self {
            Self::Kick(hit) => hit.is_finished(),
            Self::Snare(hit) => hit.is_finished(),
            Self::Clap(hit) => hit.is_finished(),
            Self::Metal(hit, ..) => hit.is_finished(),
        }
    }
}

fn samples(sound: Sound, seed: u32, count: usize) -> Vec<f32> {
    let mut samples = vec![0.0; count];
    Hit::new(sound, seed).render(&mut samples);
    samples
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |peak: f32, sample| peak.max(sample.abs()))
}

fn largest_step(samples: &[f32]) -> f32 {
    samples
        .windows(2)
        .fold(0.0, |step: f32, pair| step.max((pair[1] - pair[0]).abs()))
}

/// A sine at full level that neither falls nor sweeps, with no click.
fn steady_kick(hertz: f32) -> kick::Settings {
    kick::Settings {
        level: Amount::MAX,
        frequency: Frequency::new(hertz).unwrap(),
        sweep: Sweep::MIN,
        sweep_time: FallTime::MIN,
        hold: Hold::MAX,
        decay: FallTime::MAX,
        drive: Amount::MIN,
        click: Amount::MIN,
        click_tone: Shift::new(0.0).unwrap(),
        click_noise: Amount::MIN,
        click_decay: FallTime::MIN,
    }
}

fn plain_hat() -> metal::Settings {
    metal::Settings {
        level: Amount::MAX,
        decay: FallTime::MAX,
        second: Amount::MIN,
        second_decay: FallTime::MIN,
        tone: Shift::new(0.0).unwrap(),
        low_cut: Shift::new(0.0).unwrap(),
        bite: Amount::MIN,
        attack: Amount::MIN,
        attack_time: FallTime::MIN,
        swell: Amount::MIN,
        swell_time: FallTime::MIN,
    }
}

/// Returns the same model with every setting anywhere in its range.
fn any_settings(random: &mut Random, sound: Sound) -> Sound {
    let mut amount = || Amount::new(random.between(0.0, 1.0)).unwrap();
    let [first, second, third, fourth] = [(); 4].map(|()| amount());
    let mut time = || FallTime::new(random.between(0.0, 8.0)).unwrap();
    let [decay, other_decay, sweep_time] = [(); 3].map(|()| time());
    let burst_decay = BurstDecay::new(random.between(0.0, 0.5)).unwrap();
    let mut shift = || Shift::new(random.between(-64.0, 64.0)).unwrap();
    let [tone, low_cut] = [(); 2].map(|()| shift());
    let sweep = Sweep::new(random.between(0.0, 48.0)).unwrap();
    let frequency = Frequency::new(random.between(1.0, 20_000.0)).unwrap();
    match sound {
        Sound::Kick(kind, _) => Sound::Kick(
            kind,
            kick::Settings {
                level: first,
                frequency,
                sweep,
                sweep_time,
                hold: Hold::new(random.between(0.0, 0.25)).unwrap(),
                decay,
                drive: second,
                click: third,
                click_tone: tone,
                click_noise: fourth,
                click_decay: other_decay,
            },
        ),
        Sound::Snare(kind, _) => Sound::Snare(
            kind,
            snare::Settings {
                level: first,
                frequency,
                ratio: Ratio::new(random.between(0.125, 16.0)).unwrap(),
                balance: second,
                sweep,
                sweep_time,
                decay,
                drive: third,
                noise: fourth,
                noise_tone: tone,
                noise_decay: other_decay,
            },
        ),
        Sound::Metal(kind, _) => Sound::Metal(
            kind,
            metal::Settings {
                level: first,
                decay,
                second,
                second_decay: other_decay,
                tone,
                low_cut,
                bite: third,
                attack: fourth,
                attack_time: sweep_time,
                swell: second,
                swell_time: decay,
            },
        ),
        Sound::Clap(kind, _) => Sound::Clap(
            kind,
            clap::Settings {
                level: first,
                spacing: Spacing::new(random.between(0.002, 0.05)).unwrap(),
                decay: burst_decay,
                tail: second,
                tail_decay: other_decay,
                tone,
                low_cut,
            },
        ),
        _ => panic!("the sound has no model"),
    }
}

#[test]
fn every_parameter_keeps_its_range() {
    assert_range(Sweep::new, Sweep::semitones, 0.0, 48.0);
    assert_range(FallTime::new, FallTime::seconds, 0.0, 8.0);
    assert_range(Hold::new, Hold::seconds, 0.0, 0.25);
    assert_range(Amount::new, Amount::value, 0.0, 1.0);
    assert_range(Shift::new, Shift::semitones, -64.0, 64.0);
    assert_range(Spacing::new, Spacing::seconds, 0.002, 0.05);
    assert_range(BurstDecay::new, BurstDecay::seconds, 0.0, 0.5);
}

#[test]
fn splitting_a_block_changes_nothing() {
    for Preset { name, sound, .. } in ALL {
        println!("{name}");
        assert_splits_change_nothing_for(200, || {
            let mut hit = Hit::new(*sound, 1);
            move |left, _| hit.render(left)
        });
    }
}

#[test]
fn every_model_stays_finite_while_its_settings_jump() {
    for sound in [0, 1, 2, 3].map(|model| {
        let of_model = |preset: &&Preset| match preset.sound {
            Sound::Kick(..) => model == 0,
            Sound::Snare(..) => model == 1,
            Sound::Metal(metal::Kind::Cymbal, _) => model == 2,
            Sound::Clap(..) => model == 3,
            _ => false,
        };
        ALL.iter().find(of_model).unwrap().sound
    }) {
        let mut hit = Hit::new(sound, 1);
        assert_stays_finite(|random, left, _| {
            if hit.is_finished() {
                hit = Hit::new(any_settings(random, sound), random.word());
            }
            hit.set(any_settings(random, sound));
            hit.render(left);
            assert!(peak(left) < 300.0, "a peak of {}", peak(left));
        });
    }
}

#[test]
fn every_preset_is_loud_enough_and_ends() {
    for Preset { name, sound, .. } in ALL {
        let mut hit = Hit::new(*sound, 1);
        let (mut loudest, mut frames) = (0.0_f32, 0);
        while !hit.is_finished() {
            let mut block = [0.0; TICK];
            hit.render(&mut block);
            loudest = loudest.max(peak(&block));
            frames += TICK;
            assert!(frames < LONGEST, "{name} does not end");
        }
        assert!((0.5..1.05).contains(&loudest), "{name} peaks at {loudest}");
        let mut rest = [0.0; 4096];
        hit.render(&mut rest);
        assert!(peak(&rest) < 0.001, "{name} ends at {}", peak(&rest));
        assert!(hit.is_finished(), "{name} starts again");
    }
}

#[test]
fn the_level_of_a_hit_follows_its_sound() {
    for Preset { name, sound, .. } in ALL {
        let mut hit = Hit::new(*sound, 1);
        let mut last = f32::INFINITY;
        while !hit.is_finished() {
            let level = hit.level();
            let mut block = [0.0; 16 * TICK];
            hit.render(&mut block);
            let rises = matches!(sound, Sound::Clap(..));
            assert!(rises || level <= last, "{name} rises to {level}");
            assert!(
                last.is_infinite() || peak(&block) <= 3.0 * level + 0.02,
                "{name} reaches {} at a level of {level}",
                peak(&block)
            );
            last = level;
        }
        assert!(hit.level() < 0.001, "{name} ends at {}", hit.level());
    }
}

#[test]
fn a_seed_gives_the_same_hit_and_another_one_a_different_hit() {
    for Preset { name, sound, .. } in ALL {
        let hit = bits(&samples(*sound, 7, 2048));
        assert_eq!(hit, bits(&samples(*sound, 7, 2048)), "{name}");
        let differs = hit != bits(&samples(*sound, 8, 2048));
        let has_noise = match sound {
            Sound::Kick(_, settings) => settings.click_noise > Amount::MIN,
            _ => true,
        };
        assert_eq!(differs, has_noise, "{name}");
    }
}

#[test]
fn a_kick_sounds_at_its_pitch_and_level() {
    for hertz in [40.0, 110.0, 440.0] {
        let kick = samples(Sound::Kick(kick::Kind::Tom808, steady_kick(hertz)), 1, 8192);
        let error = decibels(amplitude(&kick, hertz.into()));
        assert!(error.abs() < 0.1, "{hertz} Hz has {error} dB");
        let rest = Spectrum::new(&kick).peak(0.0..20_000.0, &[hertz.into()]);
        assert!(decibels(rest) < -50.0, "{} dB beside it", decibels(rest));
    }
}

#[test]
fn drive_adds_overtones_and_keeps_the_peak() {
    let with_drive = |drive: f32| {
        let settings = kick::Settings {
            drive: Amount::new(drive).unwrap(),
            ..steady_kick(110.0)
        };
        samples(Sound::Kick(kick::Kind::Tom808, settings), 1, 8192)
    };
    let mut last = 0.0;
    for drive in [0.0, 0.5, 0.75, 1.0] {
        let kick = with_drive(drive);
        let peak = peak(&kick);
        assert!((peak - 1.0).abs() < 0.01, "{drive} peaks at {peak}");
        let third = amplitude(&kick, 330.0);
        assert!(third > last, "{drive} has {third}");
        last = third;
    }
}

#[test]
fn a_kick_falls_by_60_db_in_its_decay_after_the_hold() {
    let settings = kick::Settings {
        hold: Hold::new(0.1).unwrap(),
        decay: FallTime::new(0.5).unwrap(),
        ..steady_kick(441.0)
    };
    let kick = samples(Sound::Kick(kick::Kind::Tom808, settings), 1, 44_118);
    let around = |seconds: f32| {
        let middle = rounded(seconds * 44_117.65);
        decibels(peak(&kick[middle - 60..middle + 60]).into())
    };
    assert!(around(0.09).abs() < 0.2, "{}", around(0.09));
    let fallen = around(0.35) - around(0.6);
    assert!((fallen - 30.0).abs() < 0.5, "{fallen} dB in half the time");
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the tests pass numbers of frames below 100,000"
)]
fn rounded(frames: f32) -> usize {
    frames.round() as usize
}

#[test]
fn a_sweep_starts_above_the_pitch_by_its_interval() {
    let settings = kick::Settings {
        sweep: Sweep::new(12.0).unwrap(),
        sweep_time: FallTime::MAX,
        ..steady_kick(1000.0)
    };
    let kick = samples(Sound::Kick(kick::Kind::Tom808, settings), 1, 441);
    let cycles = kick
        .windows(2)
        .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
        .count();
    assert!((19..=20).contains(&cycles), "{cycles} cycles in 10 ms");
}

#[test]
fn a_change_of_the_settings_does_not_click() {
    let loud = steady_kick(100.0);
    let quiet = kick::Settings {
        level: Amount::MIN,
        frequency: Frequency::new(50.0).unwrap(),
        drive: Amount::MAX,
        ..loud
    };
    let mut kick = Kick::new(kick::Kind::Tom808, 1, loud);
    let mut output = [0.0; 1024];
    for (number, tick) in output.chunks_mut(TICK).enumerate() {
        kick.set(if number % 4 < 2 { loud } else { quiet });
        kick.render(tick);
    }
    let step = largest_step(&output);
    assert!(step < 0.12, "a step of {step}");
}

#[test]
fn a_snare_holds_both_of_its_sines_at_their_levels() {
    let Sound::Snare(kind, settings) = SNARE_808.sound else {
        panic!("the preset is no snare");
    };
    let settings = snare::Settings {
        ratio: Ratio::new(2.5).unwrap(),
        balance: Amount::new(0.25).unwrap(),
        sweep: Sweep::MIN,
        decay: FallTime::MAX,
        drive: Amount::MIN,
        noise: Amount::MIN,
        frequency: Frequency::new(400.0).unwrap(),
        level: Amount::MAX,
        ..settings
    };
    let snare = samples(Sound::Snare(kind, settings), 1, 4096);
    let ratio = decibels(amplitude(&snare, 400.0) / amplitude(&snare, 1000.0));
    assert!((9.0..11.0).contains(&ratio), "{ratio} dB apart");
}

/// The phase of a sine that nobody hears runs on.
#[test]
fn the_second_sine_of_a_snare_comes_back_at_the_place_that_it_would_have_reached() {
    let Sound::Snare(kind, settings) = SNARE_808.sound else {
        panic!("the preset is no snare");
    };
    let with = |balance| snare::Settings {
        balance,
        decay: FallTime::MAX,
        drive: Amount::MIN,
        noise: Amount::MIN,
        ..settings
    };
    let half = Amount::new(0.5).unwrap();
    let play = |settings: [snare::Settings; 2]| {
        let mut hit = Snare::new(kind, 1, settings[0]);
        hit.render(&mut [0.0; 9 * TICK]);
        hit.set(settings[1]);
        hit.render(&mut [0.0; 60 * TICK]);
        let mut rest = [0.0; 10 * TICK];
        hit.render(&mut rest);
        rest
    };
    let [never, back, always] =
        [[Amount::MIN; 2], [Amount::MIN, half], [half; 2]].map(|balances| play(balances.map(with)));
    let largest = |other: [f32; 10 * TICK]| {
        let differences = other.iter().zip(always).map(|(a, b)| (a - b).abs());
        differences.fold(0.0, f32::max)
    };
    assert!(largest(back) < 0.001, "{} apart", largest(back));
    assert!(largest(never) > 0.1, "{} apart", largest(never));
}

#[test]
fn the_loops_hold_the_six_oscillators_and_no_aliases() {
    let (mut pair, mut all) = (vec![0.0; 65_536], vec![0.0; 65_536]);
    Oscillators::new(3).render(loops(), &mut pair, &mut all);
    let expected = assert_oscillators(&all, 0.18);
    let other = decibels(Spectrum::new(&pair).peak(340.0..350.0, &[]) / expected);
    assert!(other < -65.0, "the pair holds {other} dB of the third");

    let mut wide = vec![0.0; 65_536];
    Oscillators::new(3).render_wide(loops(), &mut wide);
    assert_oscillators(&wide, 0.46);
}

/// Checks that `all` holds the six oscillators and nothing else, and returns the level that
/// a square of this `width` gives them.
fn assert_oscillators(all: &[f32], width: f64) -> f64 {
    let fundamentals = [558.46, 823.86, 345.44, 486.2, 630.56, 851.98];
    let expected = 2.0 / core::f64::consts::PI * (width * TAU / 2.0).sin();
    let mut found = Vec::new();
    for hertz in fundamentals {
        let kept = exact(hertz);
        let cents = 1200.0 * (kept / hertz).log2();
        assert!(cents.abs() < 5.0, "{hertz} Hz is off by {cents} cents");
        let error = decibels(amplitude(all, kept) / expected);
        assert!(error.abs() < 0.1, "{hertz} Hz has {error} dB");
        found.push(kept);
    }
    let harmonics: Vec<f64> = found
        .iter()
        .flat_map(|hertz| (0..80).map(move |number| f64::from(number) * hertz))
        .collect();
    let rest = decibels(Spectrum::new(all).peak(0.0..20_000.0, &harmonics) / expected);
    assert!(rest < -65.0, "{rest} dB lie beside the harmonics");
    expected
}

#[test]
fn both_widths_move_the_oscillators_alike() {
    let mut narrow = Oscillators::new(3);
    let mut wide = narrow.clone();
    let (mut pair, mut block) = (vec![0.0; 5000], vec![0.0; 5000]);
    narrow.render(loops(), &mut pair, &mut block);
    wide.render_wide(loops(), &mut block);
    let next = |oscillators: &mut Oscillators| {
        let mut output = [0.0; TICK];
        oscillators.render(loops(), &mut [0.0; TICK], &mut output);
        bits(&output)
    };
    assert_eq!(next(&mut narrow), next(&mut wide));
}

#[test]
fn a_cymbal_starts_evenly_wherever_the_oscillators_stand() {
    let peaks = |frames: Range<usize>| {
        let hits = (0..200).map(|seed| samples(CYMBAL_808.sound, seed, frames.end));
        let mut peaks: Vec<f32> = hits.map(|hit| peak(&hit[frames.clone()])).collect();
        peaks.sort_by(f32::total_cmp);
        peaks
    };
    let (start, rest) = (peaks(0..4)[190], peaks(44..88)[100]);
    assert!(start < 0.8 * rest, "{start} at the start, then {rest}");
}

/// Returns the power of a cymbal with some settings changed, between two times in
/// milliseconds and as a mean over several places of the oscillators.
fn cymbal_power(range: Range<usize>, change: impl Fn(&mut metal::Settings)) -> f64 {
    let mut settings = metal_settings(&CYMBAL_808);
    change(&mut settings);
    let sound = Sound::Metal(metal::Kind::Cymbal, settings);
    (0..24)
        .flat_map(|seed| samples(sound, seed, 44 * range.end)[44 * range.start..].to_vec())
        .map(|sample| f64::from(sample).powi(2))
        .sum()
}

#[test]
fn the_attack_of_a_metal_hit_is_louder_and_goes_away() {
    let gain = |range: Range<usize>, time| {
        let power = |attack| {
            cymbal_power(range.clone(), |settings| {
                (settings.attack, settings.attack_time) = (attack, seconds(time));
            })
        };
        decibels((power(Amount::MAX) / power(Amount::MIN)).sqrt())
    };
    let first = gain(0..20, 0.25);
    assert!((first - 6.02).abs() < 0.1, "{first} dB at the start");
    let middle = gain(74..76, 0.25);
    let left = 2.291 * 10_f64.powf(-3.0 * 0.075 / 0.25);
    let expected = decibels(1.0 + left);
    assert!((middle - expected).abs() < 0.3, "{middle}, not {expected}");
    let late = gain(400..420, 0.25);
    assert!(late.abs() < 0.01, "{late} dB later");
}

#[test]
fn the_second_band_of_a_cymbal_swells_in() {
    let gain = |range: Range<usize>| {
        let power = |swell| {
            cymbal_power(range.clone(), |settings| {
                settings.level = Amount::MIN;
                (settings.swell, settings.swell_time) = (swell, seconds(0.3));
            })
        };
        decibels((power(Amount::new(0.8).unwrap()) / power(Amount::MIN)).sqrt())
    };
    let first = gain(1..3);
    let expected = decibels(1.0 - 0.8 * 10_f64.powf(-3.0 * 0.002 / 0.3));
    assert!((first - expected).abs() < 1.0, "{first}, not {expected}");
    assert!(gain(500..520).abs() < 0.01);
}

#[test]
fn a_cymbal_that_starts_silent_counts_the_band_that_swells_in() {
    let settings = metal::Settings {
        level: Amount::MIN,
        swell: Amount::MAX,
        ..metal_settings(&CYMBAL_808)
    };
    let hit = Metal::new(metal::Kind::Cymbal, 1, settings);
    assert!(hit.level() < 0.000_1, "it starts at {}", hit.level());
    let settings = metal::Settings {
        swell: Amount::MIN,
        ..settings
    };
    let full = Metal::new(metal::Kind::Cymbal, 1, settings).level();
    assert!((hit.level_after_swell() - full).abs() < 0.000_1);
}

/// Returns a cymbal of even level that plays only one of its bands.
fn one_band(band: usize) -> metal::Settings {
    let levels = [[Amount::MAX, Amount::MIN], [Amount::MIN, Amount::MAX]][band];
    metal::Settings {
        level: levels[0],
        second: levels[1],
        second_decay: FallTime::MAX,
        ..plain_hat()
    }
}

/// Returns a hit that has `settings` from the start, and one that gets them in place of
/// `first` before its first segment.
fn both_ways(first: metal::Settings, settings: metal::Settings) -> [Metal; 2] {
    let new = Metal::new(metal::Kind::Cymbal, 1, settings);
    let mut moved = Metal::new(metal::Kind::Cymbal, 1, first);
    moved.set(settings);
    [new, moved]
}

/// Renders a cymbal from the oscillators of one seed.
fn cymbal_samples(mut hit: Metal, count: usize) -> Vec<f32> {
    let (mut wide, mut output) = (vec![0.0; count], vec![0.0; count]);
    Oscillators::new(1).render_wide(loops(), &mut wide);
    hit.render(&wide, &mut output);
    output
}

/// Each band of a cymbal has a high-pass of its own, and `Low cut` moves both. The gain at
/// the centre of a band has to change as that of a filter of the second order.
#[test]
fn a_moved_low_cut_moves_the_high_pass_of_each_band() {
    let gain = |hertz: f64, cut: f64| {
        let tan = |hertz: f64| (TAU / 2.0 * hertz / SAMPLE_RATE).tan();
        let place = tan(hertz) / tan(cut);
        place.powi(2) / (1.0 + place.powi(4)).sqrt()
    };
    for (band, centre, cut, semitones) in [(0, 6711.8, 16_056.0, -12.0), (1, 3214.7, 1582.7, 12.0)]
    {
        let plain = one_band(band);
        let moved = metal::Settings {
            low_cut: Shift::new(semitones).unwrap(),
            ..plain
        };
        let power = |hit| {
            let samples = cymbal_samples(hit, 32_768);
            Spectrum::new(&samples).power(0.97 * centre..1.03 * centre, &[])
        };
        let before = power(Metal::new(metal::Kind::Cymbal, 1, plain));
        let new_cut = cut * (f64::from(semitones) / 12.0).exp2();
        let expected = decibels(gain(centre, new_cut) / gain(centre, cut));
        for hit in both_ways(plain, moved) {
            let change = decibels((power(hit) / before).sqrt());
            assert!(
                (change - expected).abs() < 0.3,
                "band {band}: {change} dB, not {expected}"
            );
        }
    }
}

/// The main band of a cymbal falls in two parts. Between two decays, only their levels
/// differ.
#[test]
fn a_part_of_the_main_band_of_a_cymbal_falls_faster() {
    let settings = |decay| metal::Settings {
        decay: seconds(decay),
        ..one_band(0)
    };
    let level = |time: f64, decay: f64| {
        let fallen = |decay: f64| 10_f64.powf(-3.0 * time / decay);
        let slow = (fallen(decay) - 0.063_85) / (1.0 - 0.063_85);
        (1.0 - 0.831_6) * slow.max(0.0) + 0.831_6 * fallen(0.211_5 * decay)
    };
    let long = cymbal_samples(both_ways(plain_hat(), settings(4.0))[0].clone(), 32_768);
    for hit in both_ways(settings(4.0), settings(0.5)) {
        let short = cymbal_samples(hit, 32_768);
        for time in [0.03_f32, 0.08, 0.15] {
            let change = level_at(&short, time) - level_at(&long, time);
            let time = f64::from(time);
            let expected = decibels(level(time, 0.5) / level(time, 4.0));
            assert!(
                (change - expected).abs() < 0.3,
                "{change} dB after {time} s, not {expected}"
            );
        }
    }
}

/// A full bite adds up to 3 times the wave to a band, and less to the main one of a cymbal.
#[test]
fn the_level_of_a_metal_hit_counts_the_bite_of_each_band() {
    for (kind, band, strength) in [
        (metal::Kind::ClosedHat, 0, 1.0),
        (metal::Kind::Cymbal, 0, 0.096_6),
        (metal::Kind::Cymbal, 1, 1.0),
    ] {
        let level = |bite| {
            let settings = metal::Settings {
                bite,
                ..one_band(band)
            };
            let hit = Metal::new(kind, 1, settings);
            assert_eq!(hit.level().to_bits(), hit.level_after_swell().to_bits());
            hit.level()
        };
        let ratio = level(Amount::MAX) / level(Amount::MIN);
        assert!(
            (ratio - (1.0 + 3.0 * strength)).abs() < 0.001,
            "band {band} of {kind:?}: {ratio}"
        );
    }
}

/// Without squares, only the noise passes the bands. A sine through the same band shows
/// their gain.
#[test]
fn a_cymbal_plays_a_noise_that_its_seed_selects() {
    const CENTRE: f64 = 3214.7;
    const NOISE: f64 = 0.356_4;
    let band = 0.97 * CENTRE..1.03 * CENTRE;
    let render = |kind, seed, squares: &[f32]| {
        let mut output = vec![0.0; squares.len()];
        Metal::new(kind, seed, one_band(1)).render(squares, &mut output);
        output
    };
    let silence = vec![0.0; 32_768];
    let noises: Vec<_> = (1..9)
        .map(|seed| render(metal::Kind::Cymbal, seed, &silence))
        .collect();
    assert_ne!(bits(&noises[0]), bits(&noises[1]));
    let hat = render(metal::Kind::ClosedHat, 1, &silence);
    assert!(hat.iter().all(|sample| *sample == 0.0));

    let powers = noises
        .iter()
        .map(|noise| Spectrum::new(noise).power(band.clone(), &[]));
    let sine = render(metal::Kind::Cymbal, 1, &sine(CENTRE, 100.0));
    let gain = amplitude(&sine, CENTRE) / 100.0;
    let share = (band.end - band.start) / (SAMPLE_RATE / 2.0);
    let expected = gain.powi(2) * NOISE.powi(2) / 3.0 * share;
    let error = decibels((powers.sum::<f64>() / 8.0 / expected).sqrt());
    assert!(error.abs() < 0.5, "{error} dB");
}

/// The square of a sine holds half of it at twice its frequency.
#[test]
fn a_cymbal_adds_the_square_of_its_squares() {
    const CENTRE: f64 = 3214.7;
    let level = |hertz, height| {
        let mut output = vec![0.0; 32_768];
        let mut hit = Metal::new(metal::Kind::Cymbal, 1, one_band(1));
        hit.render(&sine(hertz, height), &mut output);
        amplitude(&output, CENTRE)
    };
    let error = decibels(level(CENTRE / 2.0, 100.0) / level(CENTRE, 0.230_5 * 100.0 * 50.0));
    assert!(error.abs() < 0.1, "{error} dB");
}

fn sine(hertz: f64, height: f64) -> Vec<f32> {
    #[expect(clippy::cast_possible_truncation, reason = "a sample needs no more")]
    (0..32_768)
        .map(|frame| (height * (TAU * hertz * f64::from(frame) / SAMPLE_RATE).sin()) as f32)
        .collect()
}

/// While both levels are 0, a cymbal computes nothing but the places of its noise.
#[test]
fn the_noise_of_a_cymbal_moves_on_in_silence() {
    let render = |silent: Range<usize>| {
        let mut hit = Metal::new(metal::Kind::Cymbal, 1, one_band(1));
        let mut output = vec![0.0; 16_384];
        for (number, output) in output.chunks_mut(TICK).enumerate() {
            let settings = one_band(1);
            hit.set(metal::Settings {
                second: if silent.contains(&number) {
                    Amount::MIN
                } else {
                    settings.second
                },
                ..settings
            });
            hit.render(&[0.0; TICK], output);
        }
        output
    };
    let (whole, paused) = (render(0..0), render(100..200));
    assert!(peak(&paused[TICK * 110..TICK * 200]) < 0.000_001);
    let pairs = paused[TICK * 300..].iter().zip(&whole[TICK * 300..]);
    let errors: Vec<f32> = pairs.map(|(paused, whole)| paused - whole).collect();
    assert!(peak(&errors) < 0.000_1 * peak(&whole));
}

/// Returns the frequency that the loops keep for one of `fundamentals`.
fn exact(hertz: f64) -> f64 {
    let loops: [(f64, [f64; 2]); 3] = [
        (1660.0, [21.0, 31.0]),
        (637.0, [5.0, 7.0]),
        (1399.0, [20.0, 27.0]),
    ];
    loops
        .iter()
        .flat_map(|(frames, cycles)| cycles.map(|cycles| cycles * SAMPLE_RATE / frames))
        .min_by(|a, b| (a - hertz).abs().total_cmp(&(b - hertz).abs()))
        .unwrap()
}

#[test]
fn slices_of_different_lengths_keep_the_frames_that_only_one_has() {
    let (mut pair, mut all) = ([9.0; 20], [9.0; 40]);
    Oscillators::new(1).render(loops(), &mut pair, &mut all);
    assert!(peak(&pair) < 6.0);
    assert_eq!(all[20..], [9.0; 20]);

    let mut output = [9.0; 40];
    Metal::new(metal::Kind::ClosedHat, 1, plain_hat()).render(&pair, &mut output);
    assert_eq!(output[20..], [9.0; 20]);
}

#[test]
fn a_hat_has_little_below_its_low_cut() {
    let hat = samples(Sound::Metal(metal::Kind::ClosedHat, plain_hat()), 1, 16_384);
    let spectrum = Spectrum::new(&hat);
    let low = decibels(
        (spectrum.power(20.0..2000.0, &[]) / spectrum.power(4000.0..20_000.0, &[])).sqrt(),
    );
    assert!(low < -30.0, "{low} dB below 2 kHz");
}

#[test]
fn a_clap_has_four_bursts_at_its_spacing() {
    let settings = clap::Settings {
        level: Amount::MAX,
        spacing: Spacing::new(0.02).unwrap(),
        decay: BurstDecay::new(0.01).unwrap(),
        tail: Amount::MIN,
        tail_decay: FallTime::MIN,
        tone: Shift::new(12.0).unwrap(),
        low_cut: Shift::new(0.0).unwrap(),
    };
    for kind in [clap::Kind::Clap808, clap::Kind::Clap909] {
        let clap = samples(Sound::Clap(kind, settings), 1, 5 * 882);
        let bursts: Vec<bool> = clap
            .chunks(441)
            .map(|part| peak(part) > 0.1 * peak(&clap))
            .collect();
        assert_eq!(bursts[..7], [true, false, true, false, true, false, true]);
        assert!(!bursts[9], "{kind:?} has a fifth burst");
    }
}

#[test]
fn the_click_of_a_kick_is_brighter_with_a_higher_tone() {
    let Sound::Kick(kind, settings) = KICK_808.sound else {
        panic!("the preset is no kick");
    };
    let bright_part = |semitones: f32| {
        let settings = kick::Settings {
            click: Amount::MAX,
            click_tone: Shift::new(semitones).unwrap(),
            ..settings
        };
        Spectrum::new(&samples(Sound::Kick(kind, settings), 1, 4096)).power(2000.0..10_000.0, &[])
    };
    let gain = bright_part(24.0) / bright_part(0.0);
    assert!(gain > 2.0, "only {gain} times");
}

fn snare_settings(preset: &Preset) -> snare::Settings {
    match preset.sound {
        Sound::Snare(_, settings) => settings,
        _ => panic!("the preset is no snare"),
    }
}

fn metal_settings(preset: &Preset) -> metal::Settings {
    match preset.sound {
        Sound::Metal(_, settings) => settings,
        _ => panic!("the preset is no metal"),
    }
}

fn seconds(time: f32) -> FallTime {
    FallTime::new(time).unwrap()
}

/// Returns the seconds until a hit is finished.
fn length(sound: Sound) -> f32 {
    let mut hit = Hit::new(sound, 1);
    let mut ticks = 0_u16;
    while !hit.is_finished() {
        hit.render(&mut [0.0; TICK]);
        ticks += 1;
    }
    f32::from(ticks) * f32::from(TICK_FRAMES) / 44_117.65
}

/// Returns the level in decibels around a time in seconds.
fn level_at(samples: &[f32], time: f32) -> f64 {
    let middle = rounded(time * 44_117.65);
    let part = &samples[middle - 220..middle + 220];
    let sum: f64 = part.iter().map(|sample| f64::from(*sample).powi(2)).sum();
    decibels((sum / 440.0).sqrt())
}

/// Returns the pitch between two frames from the rising zero crossings.
fn pitch(samples: &[f32], from: usize, to: usize) -> f64 {
    let crossings: Vec<f64> = (from..to)
        .filter(|place| samples[*place] < 0.0 && samples[place + 1] >= 0.0)
        .map(|place| {
            let (before, after) = (f64::from(samples[place]), f64::from(samples[place + 1]));
            f64::from(u32::try_from(place).unwrap()) - before / (after - before)
        })
        .collect();
    let cycles = u32::try_from(crossings.len() - 1).unwrap();
    f64::from(cycles) * SAMPLE_RATE / (crossings[crossings.len() - 1] - crossings[0])
}

#[test]
fn the_presets_are_complete_and_their_names_fit_the_screen() {
    let names: Vec<&str> = ALL.iter().map(|preset| preset.name).collect();
    let of = |machine: &str| {
        names
            .iter()
            .filter(|name| name.starts_with(machine))
            .count()
    };
    assert_eq!([of("808 "), of("909 "), names.len()], [17, 10, 27]);
    for (place, name) in names.iter().enumerate() {
        assert!(name.len() <= 12, "{name}");
        assert!(!names[..place].contains(name), "{name} is there twice");
    }
}

#[test]
fn the_drums_of_the_presets_end_at_the_pitches_of_the_machines() {
    let mut pitches = Vec::new();
    for Preset { name, sound, .. } in ALL {
        let Sound::Kick(..) = sound else {
            continue;
        };
        let end = rounded(0.95 * 44_117.65 * length(*sound)).min(8800);
        let samples = samples(*sound, 1, end + 2);
        pitches.push((*name, pitch(&samples, 2 * end / 5, end)));
    }
    let expected = [
        ("808 Kick", 50.0),
        ("808 Kick S", 50.0),
        ("808 Tom L", 89.0),
        ("808 Tom M", 136.0),
        ("808 Tom H", 189.0),
        ("808 Conga L", 201.0),
        ("808 Conga M", 282.0),
        ("808 Conga H", 413.0),
        ("909 Kick", 53.0),
        ("909 Kick S", 53.0),
        ("909 Kick Sf", 53.0),
    ];
    assert_eq!(pitches.len(), expected.len(), "{pitches:?}");
    for ((name, hertz), (expected_name, expected)) in pitches.into_iter().zip(expected) {
        assert_eq!(name, expected_name);
        assert!((hertz / expected - 1.0).abs() < 0.1, "{name}: {hertz} Hz");
    }
}

#[test]
fn a_level_of_0_for_a_few_ticks_ends_no_hit() {
    let silent = |sound| match sound {
        Sound::Metal(kind, settings) => Sound::Metal(
            kind,
            metal::Settings {
                level: Amount::MIN,
                second: Amount::MIN,
                ..settings
            },
        ),
        Sound::Snare(kind, settings) => Sound::Snare(
            kind,
            snare::Settings {
                noise: Amount::MIN,
                ..settings
            },
        ),
        Sound::Kick(kind, settings) => Sound::Kick(
            kind,
            kick::Settings {
                click: Amount::MIN,
                ..settings
            },
        ),
        sound => sound,
    };
    let noise_only = |preset: &Preset| {
        let settings = snare::Settings {
            level: Amount::MIN,
            decay: FallTime::MIN,
            noise: Amount::MAX,
            noise_decay: seconds(0.5),
            ..snare_settings(preset)
        };
        Sound::Snare(snare::Kind::Snare808, settings)
    };
    let click_only = Sound::Kick(
        kick::Kind::Kick808,
        kick::Settings {
            level: Amount::MIN,
            hold: Hold::MIN,
            decay: FallTime::MIN,
            click: Amount::MAX,
            click_noise: Amount::MAX,
            click_decay: seconds(0.5),
            ..steady_kick(100.0)
        },
    );
    let hits = [
        OPEN_HAT_808.sound,
        CYMBAL_808.sound,
        COWBELL_808.sound,
        noise_only(&SNARE_808),
        click_only,
    ];
    for sound in hits {
        let mut hit = Hit::new(sound, 1);
        let mut block = [0.0; 40 * TICK];
        hit.render(&mut block);
        hit.set(silent(sound));
        for _ in 0..10 {
            hit.render(&mut block[..TICK]);
            assert!(!hit.is_finished(), "{sound:?} ends");
        }
        hit.set(sound);
        hit.render(&mut block);
        assert!(peak(&block) > 0.02, "{sound:?} stays silent");
    }
}

#[test]
fn a_kick_is_finished_only_after_its_click() {
    let settings = kick::Settings {
        level: Amount::MIN,
        hold: Hold::MIN,
        decay: FallTime::MIN,
        click: Amount::MAX,
        click_noise: Amount::new(0.5).unwrap(),
        click_decay: seconds(0.3),
        ..steady_kick(100.0)
    };
    let length = length(Sound::Kick(kick::Kind::Kick909, settings));
    assert!((0.35..0.45).contains(&length), "{length} s");
}

#[test]
fn a_kick_is_silent_from_the_frame_after_it_is_finished() {
    let settings = kick::Settings {
        hold: Hold::MIN,
        decay: seconds(0.03),
        ..steady_kick(5000.0)
    };
    let mut kick = Kick::new(kick::Kind::Kick909, 1, settings);
    let mut last = [0.0];
    while !kick.is_finished() {
        kick.render(&mut last);
    }
    let mut rest = [1.0; 4 * TICK];
    kick.render(&mut rest);
    assert!(peak(&rest) == 0.0, "{}", peak(&rest));
}

#[test]
fn the_level_of_a_kick_includes_its_click() {
    for click_noise in [Amount::MIN, Amount::MAX] {
        let settings = kick::Settings {
            level: Amount::MIN,
            click: Amount::MAX,
            click_noise,
            click_decay: seconds(0.1),
            click_tone: Shift::new(24.0).unwrap(),
            ..steady_kick(100.0)
        };
        let mut kick = Kick::new(kick::Kind::Kick808, 1, settings);
        let level = kick.level();
        let mut block = [0.0; 512];
        kick.render(&mut block);
        let peak = peak(&block);
        assert!(peak > 0.2 && peak <= level, "{peak} at a level of {level}");
    }
}

#[test]
fn a_kick_is_cut_off_before_an_even_fall_would_end() {
    let settings = kick::Settings {
        hold: Hold::MIN,
        decay: seconds(1.0),
        ..steady_kick(100.0)
    };
    for (kind, expected) in [
        (kick::Kind::Tom808, 80.0 / 60.0),
        (kick::Kind::Kick808, 54.1 / 60.0),
        (kick::Kind::Kick909, 35.4 / 60.0),
    ] {
        let length = length(Sound::Kick(kind, settings));
        assert!(
            (length - expected).abs() < 0.01,
            "{kind:?} takes {length} s"
        );
    }
}

#[test]
fn the_sweep_of_a_kick_has_a_slow_part() {
    let settings = kick::Settings {
        sweep: Sweep::new(24.0).unwrap(),
        sweep_time: seconds(0.05),
        ..steady_kick(1000.0)
    };
    let kick = samples(Sound::Kick(kick::Kind::Kick808, settings), 1, 5000);
    let left = pitch(&kick, 2100, 2300) - 1000.0;
    let expected = 3000.0 * 0.125 * 10_f64.powf(-3.0 * 2200.0 / SAMPLE_RATE / 0.2);
    assert!(
        (left / expected - 1.0).abs() < 0.15,
        "{left} Hz, not {expected}"
    );
}

#[test]
fn a_kick_rises_within_a_few_frames() {
    let first = |kind| samples(Sound::Kick(kind, steady_kick(50.0)), 1, 4);
    let steps = first(kick::Kind::Kick909);
    let full = steps[3] / (3.0 * 0.306 + 0.082);
    for (step, share) in steps.iter().zip([0.306, 0.612, 0.918]) {
        assert!((step / full - share).abs() < 0.03, "{steps:?}");
    }
    assert!(steps[3] > 0.5, "{steps:?}");
}

#[test]
fn the_sweep_of_a_snare_falls_by_60_db_in_its_time() {
    let settings = snare::Settings {
        level: Amount::MAX,
        frequency: Frequency::new(1000.0).unwrap(),
        balance: Amount::MIN,
        sweep: Sweep::new(12.0).unwrap(),
        sweep_time: seconds(0.3),
        decay: FallTime::MAX,
        drive: Amount::MIN,
        noise: Amount::MIN,
        ..snare_settings(&SNARE_808)
    };
    let snare = samples(Sound::Snare(snare::Kind::Snare808, settings), 1, 5000);
    for (from, to) in [(100, 300), (4300, 4500)] {
        let middle = f64::from(u32::try_from(from + to).unwrap()) / 2.0 / SAMPLE_RATE;
        let expected = 1000.0 * (1.0 + 10_f64.powf(-3.0 * middle / 0.3));
        let found = pitch(&snare, from, to);
        assert!(
            (found / expected - 1.0).abs() < 0.02,
            "{found}, not {expected}"
        );
    }
}

#[test]
fn the_second_sine_of_a_snare_has_a_decay_of_its_own() {
    for (kind, part) in [
        (snare::Kind::Snare808, 0.28),
        (snare::Kind::Snare909, 0.74),
        (snare::Kind::Tom909, 0.929),
        (snare::Kind::Rim808, 0.546),
        (snare::Kind::Claves808, 0.039_8),
    ] {
        let settings = snare::Settings {
            level: Amount::MAX,
            frequency: Frequency::new(1000.0).unwrap(),
            balance: Amount::MAX,
            ratio: Ratio::new(1.0).unwrap(),
            sweep: Sweep::MIN,
            decay: FallTime::MAX,
            drive: Amount::MIN,
            noise: Amount::MIN,
            ..snare_settings(&SNARE_808)
        };
        let snare = samples(Sound::Snare(kind, settings), 1, 12_000);
        let fallen = level_at(&snare, 0.05) - level_at(&snare, 0.25);
        let expected = 60.0 * 0.2 / (8.0 * part);
        assert!(
            (fallen / expected - 1.0).abs() < 0.05,
            "{kind:?}: {fallen} dB"
        );
    }
}

#[test]
fn a_snare_that_leans_has_even_overtones() {
    let second = |kind| {
        let settings = snare::Settings {
            level: Amount::MAX,
            frequency: Frequency::new(1000.0).unwrap(),
            balance: Amount::MIN,
            sweep: Sweep::MIN,
            decay: FallTime::MAX,
            drive: Amount::MIN,
            noise: Amount::MIN,
            ..snare_settings(&SNARE_808)
        };
        let snare = samples(Sound::Snare(kind, settings), 1, 8192);
        decibels(amplitude(&snare, 2000.0) / amplitude(&snare, 1000.0))
    };
    assert!(second(snare::Kind::Snare808) < -60.0);
    for (kind, lean) in [
        (snare::Kind::Snare909, 0.271),
        (snare::Kind::Tom909, 0.282),
        (snare::Kind::Rim808, 0.549),
        (snare::Kind::Rim909, 0.022_9),
    ] {
        let expected = decibels(4.0 / (3.0 * TAU) * lean / (1.0 - lean / 2.0));
        let found = second(kind);
        assert!(
            (found - expected).abs() < 1.0,
            "{kind:?}: {found}, not {expected}"
        );
    }
}

#[test]
fn the_noise_of_a_snare_has_a_decay_and_a_cut_of_its_own() {
    let settings = snare::Settings {
        level: Amount::MIN,
        decay: FallTime::MIN,
        sweep: Sweep::MIN,
        noise: Amount::MAX,
        noise_decay: seconds(0.6),
        ..snare_settings(&SNARE_909)
    };
    let even = length(Sound::Snare(snare::Kind::Snare808, settings));
    assert!((even - 0.8).abs() < 0.01, "{even} s");
    let cut = length(Sound::Snare(snare::Kind::Snare909, settings));
    assert!((cut - 0.6 * 8.73 / 60.0).abs() < 0.005, "{cut} s");
}

#[test]
fn the_bands_of_a_metal_hit_fall_on_their_own_and_are_cut_off() {
    let settings = metal::Settings {
        level: Amount::MAX,
        second: Amount::MAX,
        ..plain_hat()
    };
    let with = |kind, decay, second_decay| {
        Sound::Metal(
            kind,
            metal::Settings {
                decay: seconds(decay),
                second_decay: seconds(second_decay),
                ..settings
            },
        )
    };
    for (kind, cut) in [
        (metal::Kind::ClosedHat, 42.5),
        (metal::Kind::OpenHat, 6.2),
        (metal::Kind::Cymbal, 23.9),
    ] {
        let length = length(with(kind, 1.0, 0.0));
        assert!(
            (length - cut / 60.0).abs() < 0.01,
            "{kind:?} takes {length} s"
        );
    }
    let long = length(with(metal::Kind::Cymbal, 0.1, 1.0));
    assert!((long - 23.57 / 60.0).abs() < 0.01, "{long} s");
    let bell = length(with(metal::Kind::Cowbell, 0.1, 0.3));
    assert!((bell - 0.4).abs() < 0.01, "{bell} s");
}

#[test]
fn a_part_of_the_squares_passes_beside_the_bands_of_a_cowbell() {
    let settings = metal::Settings {
        level: Amount::MAX,
        decay: FallTime::MAX,
        bite: Amount::MIN,
        ..metal_settings(&COWBELL_808)
    };
    let bell = samples(Sound::Metal(metal::Kind::Cowbell, settings), 1, 16_384);
    let mut pair = vec![0.0; 16_384];
    Oscillators::new(1).render(loops(), &mut pair, &mut vec![0.0; 16_384]);
    let high = |samples: &[f32]| Spectrum::new(samples).power(10_000.0..20_000.0, &[]).sqrt();
    let share = high(&bell) / high(&pair);
    assert!((0.13..0.22).contains(&share), "a share of {share}");
}

#[test]
fn the_last_burst_and_the_tail_of_a_clap_fall_as_set() {
    let bursts = clap::Settings {
        level: Amount::MAX,
        spacing: Spacing::new(0.01).unwrap(),
        decay: BurstDecay::new(0.1).unwrap(),
        tail: Amount::MIN,
        tail_decay: FallTime::MAX,
        tone: Shift::new(0.0).unwrap(),
        low_cut: Shift::new(0.0).unwrap(),
    };
    for (kind, factor) in [(clap::Kind::Clap808, 5.92), (clap::Kind::Clap909, 5.09)] {
        let length = length(Sound::Clap(kind, bursts));
        let expected = 0.03 + 0.1 * factor * 80.0 / 60.0;
        assert!(
            (length - expected).abs() < 0.01,
            "{kind:?} takes {length} s"
        );
    }
    let Sound::Clap(kind, settings) = CLAP_808.sound else {
        panic!("the preset is no clap");
    };
    let tail = clap::Settings {
        level: Amount::MIN,
        tail: Amount::MAX,
        tail_decay: seconds(1.0),
        ..settings
    };
    let length = length(Sound::Clap(kind, tail));
    assert!((length - 80.0 / 60.0).abs() < 0.01, "{length} s");
    let samples = samples(Sound::Clap(kind, tail), 1, 44_118);
    let fallen = level_at(&samples, 0.1) - level_at(&samples, 0.8);
    assert!((fallen - 42.0).abs() < 4.0, "{fallen} dB in 0.7 s");
}

#[test]
fn a_snare_with_a_short_decay_ends_without_a_step() {
    for kind in [
        snare::Kind::Rim808,
        snare::Kind::Snare909,
        snare::Kind::Tom909,
        snare::Kind::Rim909,
    ] {
        let settings = snare::Settings {
            level: Amount::MAX,
            decay: FallTime::MIN,
            noise: Amount::MIN,
            noise_decay: FallTime::MIN,
            ..snare_settings(&SNARE_909)
        };
        let mut snare = Snare::new(kind, 1, settings);
        while !snare.is_finished() {
            snare.render(&mut [0.0; TICK]);
        }
        let mut next = [0.0];
        snare.render(&mut next);
        assert!(peak(&next) <= 0.000_1, "{kind:?} ends at {}", next[0]);
    }
}

/// Returns a sound once for each named setting, with only this setting changed.
macro_rules! one_changed {
    ($sound:path, $kind:expr, $settings:expr, $($field:ident: $value:expr),+) => {
        vec![$((stringify!($field), {
            let mut settings = $settings;
            settings.$field = $value;
            $sound($kind, settings)
        })),+]
    };
}

/// Returns `sound` once for each setting that acts on a hit after its start, with only this
/// setting changed.
fn with_one_change(sound: Sound) -> Vec<(&'static str, Sound)> {
    let amount = Amount::new(0.35).unwrap();
    let frequency = Frequency::new(333.0).unwrap();
    let sweep = Sweep::new(19.0).unwrap();
    let shift = Shift::new(7.0).unwrap();
    let time = seconds(0.7);
    match sound {
        Sound::Kick(kind, settings) => one_changed!(
            Sound::Kick, kind, settings,
            level: amount, frequency: frequency, sweep: sweep, sweep_time: time, decay: time,
            drive: amount, click: amount, click_tone: shift, click_noise: amount,
            click_decay: time
        ),
        Sound::Snare(kind, settings) => one_changed!(
            Sound::Snare, kind, settings,
            level: amount, frequency: frequency, ratio: Ratio::new(3.3).unwrap(),
            balance: amount, sweep: sweep, sweep_time: time, decay: time, drive: amount,
            noise: amount, noise_tone: shift, noise_decay: time
        ),
        Sound::Metal(kind, settings) => one_changed!(
            Sound::Metal, kind, settings,
            level: amount, decay: time, second: amount, second_decay: time, tone: shift,
            low_cut: shift, bite: amount, attack: amount, attack_time: time, swell: amount,
            swell_time: time
        ),
        Sound::Clap(kind, settings) => one_changed!(
            Sound::Clap, kind, settings,
            level: amount, decay: BurstDecay::new(0.21).unwrap(), tail: amount,
            tail_decay: time, tone: shift, low_cut: shift
        ),
        _ => panic!("the sound has no model"),
    }
}

/// Returns a sound of each model in which every setting can be heard.
fn sounds_with_every_part() -> [Sound; 4] {
    let half = Amount::new(0.5).unwrap();
    let kick = kick::Settings {
        sweep: Sweep::new(12.0).unwrap(),
        sweep_time: seconds(0.2),
        hold: Hold::MIN,
        decay: seconds(0.3),
        drive: half,
        click: half,
        click_noise: half,
        click_decay: seconds(0.3),
        ..steady_kick(100.0)
    };
    let snare = snare::Settings {
        balance: half,
        sweep: Sweep::new(12.0).unwrap(),
        sweep_time: seconds(0.2),
        noise: half,
        noise_decay: seconds(0.3),
        ..snare_settings(&SNARE_909)
    };
    let metal = metal::Settings {
        second: half,
        attack: half,
        swell: Amount::MAX,
        ..metal_settings(&CYMBAL_808)
    };
    [
        Sound::Kick(kick::Kind::Kick909, kick),
        Sound::Snare(snare::Kind::Snare909, snare),
        Sound::Metal(metal::Kind::Cymbal, metal),
        CLAP_808.sound,
    ]
}

/// Returns what follows the third tick of a hit that gets `changes` one after the other
/// there.
fn after_changes(sound: Sound, changes: &[Sound]) -> [f32; 100 * TICK] {
    let mut hit = Hit::new(sound, 1);
    hit.render(&mut [0.0; 3 * TICK]);
    for changed in changes {
        hit.set(*changed);
    }
    let mut rest = [0.0; 100 * TICK];
    hit.render(&mut rest);
    rest
}

#[test]
fn every_setting_acts_on_a_hit_that_sounds() {
    for sound in sounds_with_every_part() {
        let plain = after_changes(sound, &[sound]);
        for (setting, changed) in with_one_change(sound) {
            let difference = after_changes(sound, &[changed]).into_iter().zip(plain);
            let largest = peak(&difference.map(|(a, b)| a - b).collect::<Vec<_>>());
            assert!(largest > 0.001, "{setting} moves {sound:?} by {largest}");
        }
    }
}

#[test]
fn a_change_ahead_of_a_segment_outlives_the_next_call() {
    for sound in sounds_with_every_part() {
        for (setting, changed) in with_one_change(sound) {
            let once = after_changes(sound, &[changed]);
            let twice = after_changes(sound, &[changed, changed]);
            assert!(once.iter().eq(&twice), "{sound:?} forgets {setting}");
        }
    }
}

#[test]
fn a_new_sweep_time_acts_on_a_bass_drum_that_sounds() {
    for kind in [kick::Kind::Kick808, kick::Kind::Tom808, kick::Kind::Kick909] {
        let long = kick::Settings {
            sweep: Sweep::new(24.0).unwrap(),
            sweep_time: seconds(1.0),
            ..steady_kick(100.0)
        };
        let short = kick::Settings {
            sweep_time: FallTime::MIN,
            ..long
        };
        let cycles = |settings| {
            let rest = after_changes(Sound::Kick(kind, long), &[Sound::Kick(kind, settings)]);
            let pairs = rest.windows(2);
            pairs.filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count()
        };
        let [kept, changed] = [long, short].map(cycles);
        assert!(kept >= 15, "{kind:?} keeps {kept} cycles");
        assert!((6..=9).contains(&changed), "{kind:?} has {changed} cycles");
    }
}

/// Both parts of the sweep take the new time.
#[test]
fn a_sweep_time_from_before_the_first_segment_counts_from_the_start() {
    for kind in [kick::Kind::Kick808, kick::Kind::Tom808, kick::Kind::Kick909] {
        let settings = kick::Settings {
            sweep: Sweep::new(24.0).unwrap(),
            sweep_time: seconds(0.2),
            ..steady_kick(100.0)
        };
        let mut changed = Kick::new(kind, 1, settings);
        let settings = kick::Settings {
            sweep_time: seconds(0.05),
            ..settings
        };
        changed.set(settings);
        let mut plain = Kick::new(kind, 1, settings);
        let mut first = [0.0; 100 * TICK];
        let mut second = first;
        changed.render(&mut first);
        plain.render(&mut second);
        assert!(first.iter().eq(&second), "{kind:?} mixes two times");
    }
}

#[test]
fn the_noise_of_a_click_goes_on_while_nobody_hears_it() {
    let render = |level| {
        let mut settings = kick::Settings {
            click: Amount::MAX,
            click_noise: Amount::new(level).unwrap(),
            click_decay: FallTime::MAX,
            ..steady_kick(100.0)
        };
        let mut kick = Kick::new(kick::Kind::Kick909, 1, settings);
        kick.render(&mut [0.0; 4 * TICK]);
        settings.click_noise = Amount::MAX;
        kick.set(settings);
        let mut rest = [0.0; 4 * TICK];
        kick.render(&mut rest);
        bits(&rest)
    };
    assert_eq!(render(0.0), render(1e-30));
}
