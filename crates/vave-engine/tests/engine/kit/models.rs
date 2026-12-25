use vave_dsp::drums::{
    clap::Clap,
    kick::Kick,
    metal::{Kind, Loops, Metal, Oscillators},
    presets::{self, Preset, Sound},
    snare::Snare,
};
use vave_engine::kit::model_descriptor;
use vave_mod::{Norm, Sum, hash};

use super::stage::{
    CLOSED_HAT, COWBELL, CYMBAL, KICK_808, NOISE, OPEN_HAT, RIM_808, SNARE_808, Stage, hit,
    largest, memory, number, render, sound,
};

const FIRST: u8 = 66;

/// The preset with the default values of each entry of `Sample`, from the first model on.
pub(super) const PRESETS: [&Preset; 15] = [
    &presets::KICK_808,
    &presets::KICK_909,
    &presets::LOW_TOM_808,
    &presets::LOW_TOM_909,
    &presets::SNARE_808,
    &presets::SNARE_909,
    &presets::RIM_808,
    &presets::RIM_909,
    &presets::CLAVES_808,
    &presets::CLOSED_HAT_808,
    &presets::OPEN_HAT_808,
    &presets::CYMBAL_808,
    &presets::COWBELL_808,
    &presets::CLAP_808,
    &presets::CLAP_909,
];

/// Returns the settings of a preset by the numbers of a hit.
fn settings(sound: &Sound) -> Vec<(u8, f32)> {
    match sound {
        Sound::Kick(_, kick) => vec![
            (1, kick.click.value()),
            (2, kick.click_tone.semitones()),
            (3, kick.level.value()),
            (4, kick.frequency.hertz()),
            (5, kick.sweep.semitones()),
            (6, kick.sweep_time.seconds()),
            (7, kick.hold.seconds()),
            (8, kick.click_noise.value()),
            (9, kick.decay.seconds()),
            (12, kick.click_decay.seconds()),
            (13, kick.drive.value()),
        ],
        Sound::Snare(_, snare) => vec![
            (1, snare.noise.value()),
            (2, snare.noise_tone.semitones()),
            (3, snare.level.value()),
            (4, snare.frequency.hertz()),
            (5, snare.sweep.semitones()),
            (6, snare.sweep_time.seconds()),
            (7, snare.ratio.value()),
            (8, snare.balance.value()),
            (9, snare.decay.seconds()),
            (12, snare.noise_decay.seconds()),
            (13, snare.drive.value()),
        ],
        Sound::Metal(_, metal) => vec![
            (1, metal.second.value()),
            (2, metal.tone.semitones()),
            (3, metal.level.value()),
            (4, metal.low_cut.semitones()),
            (5, metal.swell.value()),
            (6, metal.attack_time.seconds()),
            (7, metal.bite.value()),
            (8, metal.attack.value()),
            (9, metal.decay.seconds()),
            (12, metal.second_decay.seconds()),
            (13, metal.swell_time.seconds()),
        ],
        Sound::Clap(_, clap) => vec![
            (1, clap.tail.value()),
            (2, clap.tone.semitones()),
            (3, clap.level.value()),
            (4, clap.low_cut.semitones()),
            (5, clap.spacing.seconds()),
            (9, clap.decay.seconds()),
            (12, clap.tail_decay.seconds()),
        ],
        sound => panic!("{sound:?} is new"),
    }
}

#[test]
fn the_defaults_of_a_model_are_those_of_its_preset() {
    for (entry, preset) in (FIRST..).zip(PRESETS) {
        let expected = settings(&preset.sound);
        for (number, expected) in &expected {
            let parameter = model_descriptor(entry, *number).unwrap();
            assert_eq!(parameter.number(), *number);
            let curve = parameter.curve();
            let value = |norm: Norm| curve.apply(Sum::new(norm.to_f32()));
            let steps = parameter.default_value().steps();
            let above = value(Norm::saturating(steps + 1));
            let below = value(Norm::saturating(steps.saturating_sub(1)));
            assert!(
                (below..=above).contains(expected),
                "{} {parameter:?}: {expected}",
                preset.name
            );
        }
        for number in 0..=u8::MAX {
            let is_read = expected.iter().any(|(other, _)| *other == number);
            assert_eq!(model_descriptor(entry, number).is_some(), is_read);
        }
    }
    for entry in (0..FIRST).chain(FIRST + 15..=u8::MAX) {
        assert!((0..16).all(|number| model_descriptor(entry, number).is_none()));
    }
}

#[test]
fn a_model_names_what_its_numbers_mean() {
    let names = |entry| {
        (0..15)
            .filter_map(|number| model_descriptor(entry, number))
            .map(|parameter| parameter.name())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(66),
        [
            "Clk level",
            "Clk tone",
            "Tone level",
            "Tone freq",
            "Sweep",
            "Sweep time",
            "Hold",
            "Clk noise",
            "Decay",
            "Clk decay",
            "Drive"
        ]
    );
    assert_eq!(
        names(71),
        [
            "Nse level",
            "Nse tone",
            "Tone level",
            "Tone freq",
            "Sweep",
            "Sweep time",
            "Ratio",
            "Balance",
            "Decay",
            "Nse decay",
            "Drive"
        ]
    );
    let metal = [
        "Tail level",
        "Tone",
        "Main level",
        "Low cut",
        "Swell",
        "Atk decay",
        "Bite",
        "Attack",
        "Decay",
        "Tail decay",
        "Swell time",
    ];
    assert_eq!(names(77), metal);
    let clap = [
        "Tail level",
        "Tone",
        "Bst level",
        "Low cut",
        "Spacing",
        "Bst decay",
        "Tail decay",
    ];
    assert_eq!(names(79), clap);
}

/// Every value of a model reaches its kernel, also the values far from the defaults.
#[test]
fn a_hit_sounds_like_its_model_with_the_values_of_the_descriptors() {
    const FRAMES: usize = 8000;
    for (entry, preset) in (FIRST..).zip(PRESETS) {
        for part in [None, Some(0.5), Some(0.8)] {
            let mut memory = memory();
            let mut stage = Stage::new(&mut memory);
            stage.select(2, entry);
            let mut values = settings(&preset.sound);
            for (number, value) in &mut values {
                let parameter = model_descriptor(entry, *number).unwrap();
                let mut norm = parameter.default_value();
                if let Some(part) = part {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "the product lies between 0 and 32,768"
                    )]
                    let steps = (32_768.0 * part) as u16;
                    norm = Norm::new(steps).unwrap();
                }
                stage.set(2, *number, norm);
                *value = parameter.curve().apply(Sum::new(norm.to_f32()));
            }
            stage.play(&[hit(0, 2)]);
            stage.run(FRAMES);
            let expected = model(&preset.sound, &values, FRAMES);
            let gain = core::f32::consts::FRAC_1_SQRT_2;
            let error = stage.audio[0].iter().zip(&expected);
            let error = error.map(|(actual, expected)| (actual - gain * expected).abs());
            let error = error.fold(0.0, f32::max);
            assert!(largest(&expected) > 0.001, "{}", preset.name);
            assert!(
                error < 0.01 * largest(&expected),
                "{} {part:?}: {error}",
                preset.name
            );
        }
    }
}

/// Renders the model of `sound` with the values that belong to the numbers of a hit.
fn model(sound: &Sound, values: &[(u8, f32)], frames: usize) -> Vec<f32> {
    macro_rules! parameter {
        ($name:path, $number:literal) => {{
            let (_, value) = values
                .iter()
                .find(|(number, _)| *number == $number)
                .unwrap();
            <$name>::new(*value).unwrap()
        }};
    }
    use vave_dsp::{
        Frequency,
        drums::{
            Amount, FallTime, Hold, Shift, Sweep,
            clap::{BurstDecay, Spacing},
        },
        fm::Ratio,
    };
    let seed = hash(0, &[u32::from_be_bytes(*b"hit "), 2]);
    let mut output = vec![0.0; frames];
    match *sound {
        Sound::Kick(kind, mut kick) => {
            kick.click = parameter!(Amount, 1);
            kick.click_tone = parameter!(Shift, 2);
            kick.level = parameter!(Amount, 3);
            kick.frequency = parameter!(Frequency, 4);
            kick.sweep = parameter!(Sweep, 5);
            kick.sweep_time = parameter!(FallTime, 6);
            kick.hold = parameter!(Hold, 7);
            kick.click_noise = parameter!(Amount, 8);
            kick.decay = parameter!(FallTime, 9);
            kick.click_decay = parameter!(FallTime, 12);
            kick.drive = parameter!(Amount, 13);
            Kick::new(kind, seed, kick).render(&mut output);
        }
        Sound::Snare(kind, mut snare) => {
            snare.noise = parameter!(Amount, 1);
            snare.noise_tone = parameter!(Shift, 2);
            snare.level = parameter!(Amount, 3);
            snare.frequency = parameter!(Frequency, 4);
            snare.sweep = parameter!(Sweep, 5);
            snare.sweep_time = parameter!(FallTime, 6);
            snare.ratio = parameter!(Ratio, 7);
            snare.balance = parameter!(Amount, 8);
            snare.decay = parameter!(FallTime, 9);
            snare.noise_decay = parameter!(FallTime, 12);
            snare.drive = parameter!(Amount, 13);
            Snare::new(kind, seed, snare).render(&mut output);
        }
        Sound::Metal(kind, mut metal) => {
            metal.second = parameter!(Amount, 1);
            metal.tone = parameter!(Shift, 2);
            metal.level = parameter!(Amount, 3);
            metal.low_cut = parameter!(Shift, 4);
            metal.swell = parameter!(Amount, 5);
            metal.attack_time = parameter!(FallTime, 6);
            metal.bite = parameter!(Amount, 7);
            metal.attack = parameter!(Amount, 8);
            metal.decay = parameter!(FallTime, 9);
            metal.second_decay = parameter!(FallTime, 12);
            metal.swell_time = parameter!(FallTime, 13);
            let mut memory = memory();
            let loops = Loops::new(&mut memory);
            let (mut pair, mut all) = (vec![0.0; frames], vec![0.0; frames]);
            let mut oscillators = Oscillators::new(seed);
            if kind == Kind::Cymbal {
                oscillators.render_wide(loops, &mut all);
            } else {
                oscillators.render(loops, &mut pair, &mut all);
            }
            let squares = if kind == Kind::Cowbell { pair } else { all };
            Metal::new(kind, seed, metal).render(&squares, &mut output);
        }
        Sound::Clap(kind, mut clap) => {
            clap.tail = parameter!(Amount, 1);
            clap.tone = parameter!(Shift, 2);
            clap.level = parameter!(Amount, 3);
            clap.low_cut = parameter!(Shift, 4);
            clap.spacing = parameter!(Spacing, 5);
            clap.decay = parameter!(BurstDecay, 9);
            clap.tail_decay = parameter!(FallTime, 12);
            Clap::new(kind, seed, clap).render(&mut output);
        }
        _ => panic!("{sound:?} is new"),
    }
    output
}

#[test]
fn a_hit_keeps_its_model_and_its_settings_while_another_one_is_selected() {
    let play = |change: bool| {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory);
        stage.select(0, KICK_808);
        stage.play(&[hit(0, 0)]);
        stage.run(640);
        if change {
            stage.select(0, CYMBAL);
        }
        stage.run(6400);
        stage.audio
    };
    assert_eq!(play(true), play(false));
}

#[test]
fn metal_hits_share_the_oscillators_and_start_them_anew_after_a_rest() {
    let hats = |stage: &mut Stage<'_>| {
        stage.select(0, CLOSED_HAT);
        stage.select(1, OPEN_HAT);
        stage.select(2, COWBELL);
    };
    let count = |count, note| super::stage::Hit { count, ..note };
    let play = |hits: &[super::stage::Hit]| render(hats, hits, 30_000)[0].clone();
    let first = play(&[count(1, hit(0, 0))]);
    assert_ne!(first, play(&[count(2, hit(0, 0))]));
    assert_eq!(first, play(&[count(1, hit(0, 0))]));

    let together = play(&[count(1, hit(0, 1)), count(2, hit(640, 0))]);
    let open = play(&[count(1, hit(0, 1))]);
    let closed: Vec<_> = together
        .iter()
        .zip(&open)
        .map(|(both, open)| both - open)
        .collect();
    let alone = play(&[count(2, hit(640, 0))]);
    let is_near = |other: &[f32]| closed.iter().zip(other).all(|(a, b)| (a - b).abs() < 0.001);
    assert!(
        !is_near(&alone),
        "a hat beside another one starts no oscillators"
    );

    let later = play(&[count(1, hit(0, 0)), count(2, hit(25_600, 0))]);
    let shifted = play(&[count(2, hit(0, 0))]);
    assert_eq!(later[25_600..], shifted[..later.len() - 25_600]);
}

/// A cymbal plays from other squares than a hi-hat, and both stand at one place.
#[test]
fn a_hat_beside_a_cymbal_plays_from_the_same_oscillators_as_beside_a_cowbell() {
    let count = |count, note| super::stage::Hit { count, ..note };
    let hat_beside = |other| {
        let play = |hits: &[super::stage::Hit]| {
            let set = |stage: &mut Stage<'_>| {
                stage.select(0, CLOSED_HAT);
                stage.select(1, other);
            };
            render(set, hits, 6400)[0].clone()
        };
        let first = count(1, hit(0, 1));
        let both = play(&[first, count(2, hit(640, 0))]);
        let alone = play(&[first]);
        let hat = both.iter().zip(&alone).map(|(both, alone)| both - alone);
        hat.collect::<Vec<_>>()
    };
    let (cymbal, cowbell) = (hat_beside(CYMBAL), hat_beside(COWBELL));
    assert!(largest(&cymbal) > 0.1);
    let error = cymbal.iter().zip(&cowbell).map(|(a, b)| (a - b).abs());
    assert!(error.fold(0.0, f32::max) < 0.001);
}

/// The cymbal has a noise of its own, so it would sound without the squares.
#[test]
fn metal_is_silent_without_the_loops() {
    for entry in [CLOSED_HAT, OPEN_HAT, CYMBAL, COWBELL] {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory).without_loops();
        stage.select(0, entry);
        stage.play(&[hit(0, 0)]);
        stage.run(640);
        assert!(stage.kit.sounding_hits()[0].is_some(), "{entry} is over");
        let is_silent = stage.audio.iter().flatten().all(|sample| *sample == 0.0);
        assert!(is_silent, "{entry}");
    }
}

#[test]
fn a_lane_can_give_each_note_another_model() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    stage.select(0, KICK_808);
    stage.play(&[hit(0, 0), hit(6400, 0)]);
    stage.run(6400);
    stage.set(0, number::SAMPLE, sound(NOISE));
    stage.run(12_800);
    let noise = |stage: &mut Stage<'_>| {
        stage.select(0, KICK_808);
        stage.set(0, number::SAMPLE, sound(NOISE));
    };
    let [alone, _] = render(noise, &[hit(0, 0)], 6400);
    let second = &stage.audio[0][6400 + 1280..];
    assert_eq!(second, &alone[1280..]);
}

/// Selects a cymbal or a cowbell whose main band is silent and whose second one swells in
/// from nothing.
fn select_swelling(stage: &mut Stage<'_>, entry: u8, swell_time: Norm) {
    stage.select(0, entry);
    for (number, value) in [
        (number::TONE_LEVEL, Norm::ZERO),
        (number::SWELL, Norm::ONE),
        (number::SWELL_TIME, swell_time),
    ] {
        stage.set(0, number, value);
    }
}

/// The rim shot is the quietest hit, but it is still louder than what the first hit has
/// swelled to by then.
#[test]
fn a_hit_that_swells_in_does_not_give_way_to_a_quieter_one() {
    for swelling in [CYMBAL, COWBELL] {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory);
        select_swelling(&mut stage, swelling, Norm::ONE);
        for (number, entry) in [(1, KICK_808), (2, SNARE_808), (3, RIM_808), (4, CLOSED_HAT)] {
            stage.select(number, entry);
        }
        stage.play(&[0, 1, 2, 3].map(|number| hit(0, number)));
        stage.play(&[hit(448, 4)]);
        stage.run(480);
        let hits = stage.kit.sounding_hits().map(Option::unwrap);
        assert_eq!(
            hits.map(|hit| hit.number().number()),
            [0, 1, 2, 4],
            "the numbers of the hits on the four voices beside {swelling}"
        );
    }
}

/// At the start, nothing of these hits can be heard.
#[test]
fn a_soft_cymbal_waits_for_the_band_that_swells_in() {
    for level in [10, 20] {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory);
        select_swelling(&mut stage, CYMBAL, Norm::ONE);
        stage.play(&[super::stage::Hit { level, ..hit(0, 0) }]);
        stage.run(44_128);
        assert!(stage.kit.sounding_hits()[0].is_some(), "level {level}");
        let audio = &stage.audio[0];
        assert!(largest(&audio[..64]) < 0.000_1, "level {level}");
        assert!(largest(&audio[10_000..]) > 0.000_2, "level {level}");
    }
}
