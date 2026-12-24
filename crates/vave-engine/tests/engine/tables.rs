use vave_dsp::{
    compressor, delay, distortion, envelope, eq, filter, fm, gate, noise, oscillator, reverb,
    ring_modulator,
};
use vave_engine::{
    CHANNEL, COMPRESSOR, DISTORTION, EQ, FILTER, GATE, KIT, MIXER, RING_MODULATOR, SAMPLER,
    SYNTHESIZER,
};
use vave_mod::{
    Access, Curve, Descriptor, InsertIndex, MACROS, ModuleDescriptor, Norm, NoteValue, Patch,
    PatchChange, Place, Scope, Sum, Unit,
};
use vave_seq::TRACKS;

const INSERTS: [&ModuleDescriptor; 6] = [
    &FILTER,
    &DISTORTION,
    &EQ,
    &COMPRESSOR,
    &GATE,
    &RING_MODULATOR,
];

const MODULES: [&ModuleDescriptor; 11] = [
    &SAMPLER,
    &KIT,
    &SYNTHESIZER,
    &FILTER,
    &DISTORTION,
    &EQ,
    &COMPRESSOR,
    &GATE,
    &RING_MODULATOR,
    &CHANNEL,
    &MIXER,
];

fn parameter(module: &ModuleDescriptor, number: u8) -> Descriptor {
    let mut parameters = module.parameters().iter();
    *parameters
        .find(|parameter| parameter.number() == number)
        .unwrap()
}

fn value(parameter: Descriptor, norm: Norm) -> f32 {
    parameter.curve().apply(Sum::new(norm.to_f32()))
}

/// Returns the numbers and names that projects and the screen use, in a line each.
fn names(module: &ModuleDescriptor) -> Vec<(u8, &'static str)> {
    let parameters = module.parameters().iter();
    parameters
        .map(|parameter| (parameter.number(), parameter.name()))
        .collect()
}

fn choices(module: &ModuleDescriptor, number: u8) -> &'static [&'static str] {
    let Curve::Choices(names) = parameter(module, number).curve() else {
        panic!("parameter {number} is no choice");
    };
    names
}

/// Checks the value at 0, at 1, and of a new module, and that no other stored value lies
/// nearer to the last one.
fn assert_curve(module: &ModuleDescriptor, number: u8, [min, max, default]: [f32; 3]) {
    let parameter = parameter(module, number);
    let is_near = |value: f32, expected: f32| (value - expected).abs() <= 0.000_01 * expected.abs();
    let (first, last) = (value(parameter, Norm::ZERO), value(parameter, Norm::ONE));
    assert!(is_near(first, min), "{parameter:?} starts at {first}");
    assert!(is_near(last, max), "{parameter:?} ends at {last}");
    let steps = parameter.default_value().steps();
    let distance = |steps: u16| (value(parameter, Norm::new(steps).unwrap()) - default).abs();
    let nearest = [
        steps.saturating_sub(1),
        steps,
        (steps + 1).min(Norm::ONE.steps()),
    ]
    .into_iter()
    .map(distance)
    .fold(f32::MAX, f32::min);
    assert!(
        distance(steps) <= nearest + 0.000_001 * default.abs(),
        "{parameter:?} starts {} from {default}",
        distance(steps)
    );
    assert!(distance(steps) <= 0.001 * (max - min), "{parameter:?}");
}

const LEVEL: [f32; 3] = [0.0, 1.0, 1.0];
const PAN: [f32; 3] = [-1.0, 1.0, 0.0];
const PITCH: [f32; 3] = [-32.0, 32.0, 0.0];

/// Returns the factor of a level in decibels.
fn factor(decibels: f32) -> f32 {
    10.0_f32.powf(decibels / 20.0)
}

#[test]
fn projects_find_each_kind_of_module_by_its_number() {
    let kinds = MODULES.map(|module| module.kind().number());
    assert_eq!(kinds, [1, 2, 3, 1, 2, 3, 4, 5, 6, 0, 0]);
}

#[test]
fn a_track_takes_each_module_at_its_place() {
    let mut patch = Patch::new();
    for insert in InsertIndex::all() {
        for module in INSERTS {
            let change = PatchChange::Module(Place::Insert(insert), Some(module));
            patch.apply(&change).unwrap();
        }
    }
    let channel = PatchChange::Module(Place::Channel, Some(&CHANNEL));
    patch.apply(&channel).unwrap();
    for module in [&SAMPLER, &KIT, &SYNTHESIZER] {
        let change = PatchChange::Module(Place::Instrument, Some(module));
        patch.apply(&change).unwrap();
        for parameter in module.parameters() {
            let index = patch.parameter(Place::Instrument, parameter.number());
            assert_eq!(patch.base(index.unwrap()), parameter.default_value());
        }
    }
}

#[test]
fn the_screen_shows_each_parameter_in_its_unit() {
    let in_unit = |module: &ModuleDescriptor, unit: Unit| -> Vec<u8> {
        let parameters = module.parameters().iter();
        parameters
            .filter(|parameter| parameter.unit() == unit)
            .map(Descriptor::number)
            .collect()
    };
    let synthesizer = [Unit::Hertz, Unit::Seconds, Unit::Semitones, Unit::Percent];
    let expected: [&[u8]; 4] = [&[8], &[10, 11, 13, 16], &[4, 6, 22], &[1, 3, 5, 12, 23]];
    assert_eq!(
        synthesizer.map(|unit| in_unit(&SYNTHESIZER, unit)),
        expected
    );
    assert_eq!(in_unit(&SAMPLER, Unit::Seconds), [2, 3]);
    assert_eq!(in_unit(&SAMPLER, Unit::Semitones), [1]);
    for hit in 0..8 {
        for (offset, unit) in [
            (2, Unit::Semitones),
            (4, Unit::Hertz),
            (5, Unit::Semitones),
            (6, Unit::Seconds),
            (9, Unit::Seconds),
            (12, Unit::Seconds),
        ] {
            assert_eq!(parameter(&KIT, 16 * hit + offset).unit(), unit);
        }
    }
    assert_eq!(in_unit(&FILTER, Unit::Hertz), [2]);
    assert_eq!(in_unit(&EQ, Unit::Hertz), [1, 3, 6, 9]);
    assert_eq!(in_unit(&COMPRESSOR, Unit::Seconds), [4, 5]);
    assert_eq!(in_unit(&GATE, Unit::Seconds), [3, 4, 5]);
    assert_eq!(in_unit(&RING_MODULATOR, Unit::Hertz), [1]);
    assert_eq!(in_unit(&RING_MODULATOR, Unit::Percent), [2]);
    assert_eq!(in_unit(&MIXER, Unit::Seconds), [1, 4]);
    assert_eq!(in_unit(&MIXER, Unit::Percent), [2]);
    for module in MODULES {
        for parameter in module.parameters() {
            let is_level = matches!(parameter.curve(), Curve::Decibels { .. });
            assert_eq!(
                parameter.unit() == Unit::Decibels,
                is_level,
                "{parameter:?}"
            );
        }
    }
}

#[test]
fn modulators_move_everything_but_choices_and_macros() {
    for module in MODULES {
        for parameter in module.parameters() {
            let is_choice = matches!(parameter.curve(), Curve::Choices(_));
            let is_macro = *module == CHANNEL && usize::from(parameter.number()) < MACROS;
            let expected = if is_choice || is_macro {
                Access::AutomatedOnly
            } else {
                Access::Modulated
            };
            assert_eq!(parameter.access(), expected, "{parameter:?}");
        }
    }
}

#[test]
fn only_some_parameters_have_a_value_for_each_voice() {
    let expected: [&[u8]; 11] = [
        &[1, 4, 5],
        &[15],
        &[1, 3, 4, 5, 6, 8, 9, 19, 20],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
    ];
    for (module, expected) in MODULES.into_iter().zip(expected) {
        let parameters = module.parameters().iter();
        let numbers: Vec<u8> = parameters
            .filter(|parameter| parameter.scope() == Scope::Voice)
            .map(Descriptor::number)
            .collect();
        assert_eq!(numbers, expected);
    }
}

#[test]
fn the_engine_value_of_a_note_moves_one_parameter_of_each_instrument() {
    let expected: [&[(u8, NoteValue)]; 11] = [
        &[(1, NoteValue::Engine)],
        &[(15, NoteValue::Engine)],
        &[(8, NoteValue::Engine)],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
    ];
    for (module, expected) in MODULES.into_iter().zip(expected) {
        let parameters = module.parameters().iter();
        let values: Vec<_> = parameters
            .filter_map(|parameter| Some((parameter.number(), parameter.note_value()?)))
            .collect();
        assert_eq!(values, expected);
    }
}

#[test]
fn a_step_of_the_engine_value_is_a_semitone() {
    for (module, number) in [(&SAMPLER, 1), (&KIT, 15)] {
        let curve = parameter(module, number).curve();
        for step in -32_i8..=32 {
            let sum = Sum::new(0.5 + f32::from(step) / 64.0);
            assert!((curve.apply(sum) - f32::from(step)).abs() < 0.000_01);
        }
    }
}

#[test]
fn the_sampler_has_its_parameters() {
    let expected = [
        (0, "Speed"),
        (1, "Pitch"),
        (2, "Attack"),
        (3, "Release"),
        (4, "Level"),
        (5, "Pan"),
    ];
    assert_eq!(names(&SAMPLER), expected);
    assert_curve(&SAMPLER, 1, PITCH);
    assert_curve(&SAMPLER, 2, [0.0, 0.1, 0.001]);
    assert_curve(&SAMPLER, 3, [0.0, 1.0, 0.03]);
    assert_curve(&SAMPLER, 4, LEVEL);
    assert_curve(&SAMPLER, 5, PAN);
    assert_choice(&SAMPLER, 0, "Keep pitch");
}

fn assert_choice(module: &ModuleDescriptor, number: u8, default: &str) {
    let names = choices(module, number);
    let norm = parameter(module, number).default_value();
    let entry = norm.choice(u8::try_from(names.len()).unwrap());
    assert_eq!(names[usize::from(entry)], default);
}

#[test]
fn the_index_of_a_recording_is_its_number() {
    let names = choices(&KIT, 0);
    assert_eq!(names[0], "Off");
    for (number, name) in names.iter().enumerate().take(65).skip(1) {
        assert_eq!(*name, number.to_string());
    }
    assert_choice(&KIT, 0, "Off");
    let sounds = [
        "Noise",
        "808 kick",
        "909 kick",
        "808 tom",
        "909 tom",
        "808 snare",
        "909 snare",
        "808 rim",
        "909 rim",
        "808 claves",
        "808 hat cl",
        "808 hat op",
        "808 cymbal",
        "808 cowbell",
        "808 clap",
        "909 clap",
    ];
    assert_eq!(choices(&KIT, 0)[65..], sounds);
}

#[test]
fn each_hit_of_the_kit_has_the_same_parameters() {
    let names_of_a_hit = [
        "Sample",
        "Smp level",
        "Smp pitch",
        "Tone level",
        "Tone freq",
        "Sweep",
        "Sweep time",
        "FM ratio",
        "FM index",
        "Decay",
        "Level",
        "Pan",
        "Smp decay",
        "Feedback",
        "Choke",
    ];
    let mut expected = Vec::new();
    for hit in 0..8 {
        for (place, name) in (0..).zip(names_of_a_hit) {
            expected.push((16 * hit + place, format!("{} {name}", hit + 1)));
        }
        let first = 16 * hit;
        assert_curve(&KIT, first + 1, LEVEL);
        assert_curve(&KIT, first + 2, PITCH);
        assert_curve(&KIT, first + 3, LEVEL);
        assert_curve(&KIT, first + 4, [20.0, 5120.0, 60.0]);
        assert_curve(&KIT, first + 5, [0.0, 48.0, 24.0]);
        assert_curve(&KIT, first + 6, [0.0, 1.0, 0.05]);
        assert_curve(&KIT, first + 7, [0.125, 16.0, 1.0]);
        assert_curve(&KIT, first + 8, [0.0, 10.0, 0.0]);
        assert_curve(&KIT, first + 9, [0.0, 4.0, 0.4]);
        assert_curve(&KIT, first + 10, LEVEL);
        assert_curve(&KIT, first + 11, PAN);
        assert_curve(&KIT, first + 12, [0.0, 4.0, 0.4]);
        assert_curve(&KIT, first + 13, [0.0, 1.0, 0.0]);
        assert_eq!(choices(&KIT, first), choices(&KIT, 0));
        assert_eq!(choices(&KIT, first + 14), ["Off", "1", "2", "3", "4"]);
        assert_choice(&KIT, first + 14, "Off");
    }
    expected.push((15, "Pitch".to_owned()));
    let names: Vec<_> = names(&KIT)
        .into_iter()
        .map(|(number, name)| (number, name.to_owned()))
        .collect();
    assert_eq!(names, expected);
    assert_curve(&KIT, 15, PITCH);
}

#[test]
fn the_synthesizer_has_its_parameters() {
    let expected = [
        "Osc 1 shape",
        "Osc 1 width",
        "Osc 2 shape",
        "Osc 2 width",
        "Interval",
        "Mix",
        "Pitch",
        "Filter",
        "Cutoff",
        "Resonance",
        "Attack",
        "Decay",
        "Sustain",
        "Release",
        "Voices",
        "Retrigger",
        "Glide time",
        "Glide curve",
        "Glide when",
        "Level",
        "Pan",
        "Unison",
        "Detune",
        "Spread",
    ];
    assert_eq!(names(&SYNTHESIZER), (0..).zip(expected).collect::<Vec<_>>());
    for number in [1, 3] {
        assert_curve(&SYNTHESIZER, number, [0.05, 0.95, 0.5]);
        assert_eq!(choices(&SYNTHESIZER, number - 1), ["Saw", "Pulse"]);
        assert_choice(&SYNTHESIZER, number - 1, "Saw");
    }
    assert_curve(&SYNTHESIZER, 4, [-24.0, 24.0, 0.0]);
    assert_curve(&SYNTHESIZER, 5, [0.0, 1.0, 0.5]);
    assert_curve(&SYNTHESIZER, 6, PITCH);
    assert_curve(&SYNTHESIZER, 8, [20.0, 20_000.0, 2000.0]);
    assert_curve(&SYNTHESIZER, 9, [0.5, 40.0, 0.7]);
    assert_curve(&SYNTHESIZER, 10, [0.0, 10.0, 0.005]);
    assert_curve(&SYNTHESIZER, 11, [0.0, 10.0, 0.4]);
    assert_curve(&SYNTHESIZER, 12, [0.0, 1.0, 0.7]);
    assert_curve(&SYNTHESIZER, 13, [0.0, 10.0, 0.2]);
    assert_curve(&SYNTHESIZER, 16, [0.0, 5.0, 0.0]);
    assert_curve(&SYNTHESIZER, 19, [0.0, 1.0, factor(-12.0)]);
    assert_curve(&SYNTHESIZER, 20, PAN);
    assert_curve(&SYNTHESIZER, 22, [0.0, 1.0, 0.16]);
    assert_curve(&SYNTHESIZER, 23, [0.0, 1.0, 0.5]);
    assert_eq!(choices(&SYNTHESIZER, 21), ["Off", "On"]);
    assert_eq!(choices(&SYNTHESIZER, 7), ["Low", "Band", "High"]);
    assert_eq!(choices(&SYNTHESIZER, 14), ["1", "2", "3", "4"]);
    assert_eq!(choices(&SYNTHESIZER, 15), ["On", "Off"]);
    assert_eq!(choices(&SYNTHESIZER, 17), ["Even", "Settling"]);
    assert_eq!(choices(&SYNTHESIZER, 18), ["Always", "Connected"]);
    for (number, default) in [
        (7, "Low"),
        (14, "4"),
        (15, "On"),
        (17, "Even"),
        (18, "Always"),
        (21, "Off"),
    ] {
        assert_choice(&SYNTHESIZER, number, default);
    }
}

#[test]
fn the_inserts_have_their_parameters() {
    let filter = [(0, "On"), (1, "Type"), (2, "Cutoff"), (3, "Resonance")];
    assert_eq!(names(&FILTER), filter);
    assert_eq!(names(&DISTORTION), [(0, "On"), (1, "Drive"), (2, "Level")]);
    for module in INSERTS {
        assert_eq!(choices(module, 0), ["On", "Off"]);
        assert_choice(module, 0, "On");
    }
    assert_eq!(choices(&FILTER, 1), ["Low", "Band", "High"]);
    assert_choice(&FILTER, 1, "Low");
    assert_curve(&FILTER, 2, [20.0, 20_000.0, 20_000.0]);
    assert_curve(&FILTER, 3, [0.5, 40.0, 0.7]);
    assert_curve(&DISTORTION, 1, [0.0, 36.0, 0.0]);
    assert_curve(&DISTORTION, 2, LEVEL);
}

#[test]
fn the_equalizer_has_its_parameters() {
    let expected = [
        "On",
        "Low freq",
        "Low gain",
        "Mid 1 freq",
        "Mid 1 gain",
        "Mid 1 Q",
        "Mid 2 freq",
        "Mid 2 gain",
        "Mid 2 Q",
        "High freq",
        "High gain",
    ];
    assert_eq!(names(&EQ), (0..).zip(expected).collect::<Vec<_>>());
    for (number, default) in [(1, 100.0), (3, 500.0), (6, 2500.0), (9, 8000.0)] {
        assert_curve(&EQ, number, [40.0, 16_000.0, default]);
        assert_curve(&EQ, number + 1, [-18.0, 18.0, 0.0]);
    }
    for number in [5, 8] {
        assert_curve(&EQ, number, [0.25, 4.0, 1.0]);
    }
}

#[test]
fn the_compressor_and_the_gate_have_their_parameters() {
    let expected = [
        "On",
        "Threshold",
        "Ratio",
        "Knee",
        "Attack",
        "Release",
        "Makeup",
    ];
    assert_eq!(names(&COMPRESSOR), (0..).zip(expected).collect::<Vec<_>>());
    assert_curve(&COMPRESSOR, 1, [-60.0, 0.0, 0.0]);
    assert_curve(&COMPRESSOR, 2, [1.0, 20.0, 4.0]);
    assert_curve(&COMPRESSOR, 3, [0.0, 24.0, 6.0]);
    assert_curve(&COMPRESSOR, 4, [0.001, 0.2, 0.01]);
    assert_curve(&COMPRESSOR, 5, [0.01, 2.0, 0.1]);
    assert_curve(&COMPRESSOR, 6, [0.0, 24.0, 0.0]);

    let expected = ["On", "Threshold", "Floor", "Attack", "Hold", "Release"];
    assert_eq!(names(&GATE), (0..).zip(expected).collect::<Vec<_>>());
    assert_curve(&GATE, 1, [-80.0, 0.0, -80.0]);
    assert_curve(&GATE, 2, [0.0, 1.0, 0.0]);
    assert_curve(&GATE, 3, [0.001, 0.2, 0.001]);
    assert_curve(&GATE, 4, [0.0, 0.5, 0.05]);
    assert_curve(&GATE, 5, [0.01, 2.0, 0.1]);
}

#[test]
fn the_ring_modulator_has_its_parameters() {
    let expected = [(0, "On"), (1, "Frequency"), (2, "Mix")];
    assert_eq!(names(&RING_MODULATOR), expected);
    assert_curve(&RING_MODULATOR, 1, [4.0, 8192.0, 256.0]);
    assert_curve(&RING_MODULATOR, 2, [0.0, 1.0, 0.0]);
}

#[test]
fn the_channel_has_its_parameters_after_the_macros() {
    let expected = [
        "Macro 1",
        "Macro 2",
        "Macro 3",
        "Macro 4",
        "Level",
        "Pan",
        "Delay send",
        "Reverb send",
    ];
    assert_eq!(names(&CHANNEL), (0..).zip(expected).collect::<Vec<_>>());
    assert_curve(&CHANNEL, 4, [0.0, 1.0, factor(-6.0)]);
    assert_curve(&CHANNEL, 5, PAN);
    assert_curve(&CHANNEL, 6, [0.0, 1.0, 0.0]);
    assert_curve(&CHANNEL, 7, [0.0, 1.0, 0.0]);
}

#[test]
fn the_mixer_has_its_parameters_and_a_mute_for_each_track() {
    let expected = [
        (0, "Delay note"),
        (1, "Delay time"),
        (2, "Feedback"),
        (3, "Delay level"),
        (4, "Decay"),
        (5, "Reverb level"),
        (6, "Master level"),
        (8, "Mute 1"),
        (9, "Mute 2"),
        (10, "Mute 3"),
        (11, "Mute 4"),
    ];
    assert_eq!(names(&MIXER), expected);
    assert_eq!(MIXER.parameters().len(), 7 + TRACKS);
    let delay_notes = [
        "Free", "1/32", "1/16T", "1/16", "1/8T", "1/16.", "1/8", "1/4T", "1/8.", "1/4", "1/2",
    ];
    assert_eq!(choices(&MIXER, 0), delay_notes);
    assert_choice(&MIXER, 0, "1/8.");
    assert_curve(&MIXER, 1, [0.002, 1.0, 0.35]);
    assert_curve(&MIXER, 2, [0.0, 0.95, 0.4]);
    assert_curve(&MIXER, 4, [0.2, 20.0, 2.0]);
    for number in [3, 5, 6] {
        assert_curve(&MIXER, number, LEVEL);
    }
    for number in 8..12 {
        assert_eq!(choices(&MIXER, number), ["Off", "On"]);
        assert_choice(&MIXER, number, "Off");
    }
}

#[test]
fn a_level_just_above_silence_is_60_decibels_down() {
    for (module, number) in [(&SAMPLER, 4), (&KIT, 10), (&SYNTHESIZER, 19), (&MIXER, 6)] {
        let lowest = value(parameter(module, number), Norm::new(1).unwrap());
        assert!((lowest / factor(-60.0) - 1.0).abs() < 0.001, "{lowest}");
    }
}

fn seconds(milliseconds: f32) -> f32 {
    milliseconds / 1000.0
}

/// Checks that each parameter goes from the first value to the second one.
fn assert_ranges(ranges: &[(&ModuleDescriptor, u8, f32, f32)]) {
    for (module, number, min, max) in ranges {
        let parameter = parameter(module, *number);
        for (norm, limit) in [(Norm::ZERO, *min), (Norm::ONE, *max)] {
            let value = value(parameter, norm);
            let error = (value - limit).abs();
            assert!(error <= 0.000_01 * limit.abs(), "{parameter:?}: {value}");
        }
    }
}

#[test]
fn the_parameters_reach_the_limits_of_the_components_that_they_move() {
    assert_ranges(&[
        (
            &SYNTHESIZER,
            1,
            oscillator::Width::MIN.value(),
            oscillator::Width::MAX.value(),
        ),
        (
            &SYNTHESIZER,
            8,
            filter::Cutoff::MIN.hertz(),
            filter::Cutoff::MAX.hertz(),
        ),
        (
            &SYNTHESIZER,
            9,
            filter::Resonance::MIN.value(),
            filter::Resonance::MAX.value(),
        ),
        (
            &SYNTHESIZER,
            12,
            envelope::Sustain::MIN.value(),
            envelope::Sustain::MAX.value(),
        ),
        (
            &KIT,
            2,
            noise::Brightness::MIN.semitones(),
            noise::Brightness::MAX.semitones(),
        ),
        (&KIT, 7, fm::Ratio::MIN.value(), fm::Ratio::MAX.value()),
        (&KIT, 8, fm::Index::MIN.radians(), fm::Index::MAX.radians()),
        (
            &KIT,
            13,
            fm::Feedback::MIN.radians(),
            fm::Feedback::MAX.radians(),
        ),
        (
            &MIXER,
            2,
            delay::Feedback::MIN.value(),
            delay::Feedback::MAX.value(),
        ),
        (
            &MIXER,
            4,
            reverb::Decay::MIN.seconds(),
            reverb::Decay::MAX.seconds(),
        ),
    ]);
}

#[test]
fn the_filter_the_distortion_and_the_equalizer_reach_the_limits_of_their_kernels() {
    let (cutoff, resonance) = (filter::Cutoff::MAX.hertz(), filter::Resonance::MAX.value());
    let frequencies = (eq::BandFrequency::MIN, eq::BandFrequency::MAX);
    let gains = (eq::Gain::MIN, eq::Gain::MAX);
    let qualities = (eq::Quality::MIN, eq::Quality::MAX);
    assert_ranges(&[
        (&FILTER, 2, filter::Cutoff::MIN.hertz(), cutoff),
        (&FILTER, 3, filter::Resonance::MIN.value(), resonance),
        (
            &DISTORTION,
            1,
            distortion::Drive::MIN.decibels(),
            distortion::Drive::MAX.decibels(),
        ),
    ]);
    for number in [1, 3, 6, 9] {
        assert_ranges(&[(&EQ, number, frequencies.0.hertz(), frequencies.1.hertz())]);
        assert_ranges(&[(&EQ, number + 1, gains.0.decibels(), gains.1.decibels())]);
    }
    for number in [5, 8] {
        assert_ranges(&[(&EQ, number, qualities.0.value(), qualities.1.value())]);
    }
}

#[test]
fn the_compressor_reaches_the_limits_of_its_kernel() {
    use compressor::{Attack, Knee, Makeup, Ratio, Release, Threshold};
    assert_ranges(&[
        (
            &COMPRESSOR,
            1,
            Threshold::MIN.decibels(),
            Threshold::MAX.decibels(),
        ),
        (&COMPRESSOR, 2, Ratio::MIN.value(), Ratio::MAX.value()),
        (&COMPRESSOR, 3, Knee::MIN.decibels(), Knee::MAX.decibels()),
        (
            &COMPRESSOR,
            4,
            seconds(Attack::MIN.milliseconds()),
            seconds(Attack::MAX.milliseconds()),
        ),
        (
            &COMPRESSOR,
            5,
            seconds(Release::MIN.milliseconds()),
            seconds(Release::MAX.milliseconds()),
        ),
        (
            &COMPRESSOR,
            6,
            Makeup::MIN.decibels(),
            Makeup::MAX.decibels(),
        ),
    ]);
}

#[test]
fn the_gate_and_the_ring_modulator_reach_the_limits_of_their_kernels() {
    use gate::{Attack, Floor, Hold, Release, Threshold};
    use ring_modulator::Mix;
    assert_ranges(&[
        (
            &GATE,
            1,
            Threshold::MIN.decibels(),
            Threshold::MAX.decibels(),
        ),
        (&GATE, 2, Floor::MIN.value(), Floor::MAX.value()),
        (
            &GATE,
            3,
            seconds(Attack::MIN.milliseconds()),
            seconds(Attack::MAX.milliseconds()),
        ),
        (
            &GATE,
            4,
            seconds(Hold::MIN.milliseconds()),
            seconds(Hold::MAX.milliseconds()),
        ),
        (
            &GATE,
            5,
            seconds(Release::MIN.milliseconds()),
            seconds(Release::MAX.milliseconds()),
        ),
        (&RING_MODULATOR, 2, Mix::MIN.value(), Mix::MAX.value()),
    ]);
}
