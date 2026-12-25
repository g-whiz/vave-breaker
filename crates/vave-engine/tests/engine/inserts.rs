mod kernels;
mod knobs;
mod sweeps;

use core::{array, f64::consts::TAU};

use vave_dsp::{
    Crossfade, StereoGain,
    distortion::{Distortion, Drive},
    filter::{Cutoff, Filter, Output, Resonance},
};
use vave_engine::{
    COMPRESSOR, DISTORTION, EQ, FILTER, Fault, GATE, RING_MODULATOR, TrackReport,
    context::TickContext, slot::InsertSlot,
};
use vave_mod::{
    InsertIndex, ModuleDescriptor, ModuleKind, Norm, PatchChange, Place, SongPosition, TICK_FRAMES,
    TrackModulation,
};

use crate::{
    clicks::{SAMPLE_RATE, WINDOW, click, to_f64},
    random::Random,
};

const TICK: usize = TICK_FRAMES as usize;
const FADE_TICKS: usize = Crossfade::FRAMES / TICK;
const ON: u8 = 0;

/// The most energy that a change may put between 500 Hz and 2 kHz, in decibels relative to
/// all energy.
const LIMIT: f64 = -48.5;

const ALL: [&ModuleDescriptor; 6] = [
    &FILTER,
    &DISTORTION,
    &EQ,
    &COMPRESSOR,
    &GATE,
    &RING_MODULATOR,
];

static UNKNOWN: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(200), &[]);

type Tick = [[f32; TICK]; 2];

/// A slot with the patch of its track.
struct Rack {
    index: InsertIndex,
    modulation: TrackModulation,
    slot: InsertSlot,
    report: TrackReport,
}

impl Rack {
    fn new(module: Option<&'static ModuleDescriptor>) -> Self {
        Self::at(1, module)
    }

    fn at(index: u8, module: Option<&'static ModuleDescriptor>) -> Self {
        let index = InsertIndex::new(index).unwrap();
        let mut rack = Self {
            index,
            modulation: TrackModulation::new(),
            slot: InsertSlot::new(index),
            report: TrackReport::new(),
        };
        rack.load(module);
        rack
    }

    fn load(&mut self, module: Option<&'static ModuleDescriptor>) {
        let change = PatchChange::Module(Place::Insert(self.index), module);
        self.modulation.apply(&change).unwrap();
        self.slot.renew();
    }

    fn set(&mut self, number: u8, value: Norm) {
        let place = Place::Insert(self.index);
        let parameter = self.modulation.patch().parameter(place, number).unwrap();
        let change = PatchChange::Base(parameter, value);
        self.modulation.apply(&change).unwrap();
    }

    fn value(&self, number: u8) -> f32 {
        let place = Place::Insert(self.index);
        let parameter = self.modulation.patch().parameter(place, number).unwrap();
        self.modulation.track_value(parameter)
    }

    fn switch(&mut self, is_on: bool) {
        self.set(ON, if is_on { Norm::ZERO } else { Norm::ONE });
    }

    fn process(&mut self, [mut left, mut right]: Tick) -> Tick {
        self.modulation.tick(SongPosition::START);
        let context = TickContext::new(&self.modulation, &[], 0.0);
        self.slot
            .process(&context, &mut self.report, &mut left, &mut right);
        [left, right]
    }
}

/// Returns a tick of two sines, the right one an octave higher and at half the level.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the audio is computed with f32"
)]
fn tone(hertz: f64, phase: f64, tick: usize) -> Tick {
    [(1.0, 0.9), (2.0, 0.45)].map(|(ratio, level)| {
        array::from_fn(|frame| {
            let turns = ratio * hertz / SAMPLE_RATE * to_f64(tick * TICK + frame) + phase;
            (level * (TAU * turns).sin()) as f32
        })
    })
}

fn bits(tick: Tick) -> [[u32; TICK]; 2] {
    tick.map(|channel| channel.map(f32::to_bits))
}

/// Settings of a filter that changes a low tone clearly: `Type`, `Cutoff`, and `Resonance`.
fn strong_filter(rack: &mut Rack, kind: u8) {
    rack.set(1, Norm::for_choice(kind, 3));
    rack.set(2, Norm::saturating(6_000));
    rack.set(3, Norm::saturating(8_000));
}

#[test]
fn each_effect_gives_the_bits_of_its_kernels() {
    let mut rack = Rack::new(Some(&FILTER));
    strong_filter(&mut rack, 2);
    rack.process([[0.0; TICK]; 2]);
    let mut filter = Filter::new(
        Output::High,
        Cutoff::new(rack.value(2)).unwrap(),
        Resonance::new(rack.value(3)).unwrap(),
    );
    for tick in 0..40 {
        let input = tone(110.0, 0.1, tick);
        let [mut left, mut right] = input;
        filter.process(&mut left, &mut right);
        assert_eq!(bits(rack.process(input)), bits([left, right]));
    }

    let mut rack = Rack::new(Some(&DISTORTION));
    rack.set(1, Norm::HALF);
    rack.set(2, Norm::saturating(30_000));
    rack.process([[0.0; TICK]; 2]);
    let mut distortion = Distortion::new(Drive::new(rack.value(1)).unwrap());
    let level = rack.value(2);
    assert!((rack.value(1) - 18.0).abs() < 0.01 && level < 0.9);
    let mut gain = StereoGain::new(level, level);
    for tick in 0..40 {
        let input = tone(110.0, 0.1, tick);
        let [mut left, mut right] = input;
        distortion.process(&mut left, &mut right);
        gain.process(&mut left, &mut right);
        assert_eq!(bits(rack.process(input)), bits([left, right]));
    }
}

/// Returns the bits of a fade from a distortion to a high-pass whose cutoff moves while the
/// fade runs, from the slot and from the kernels.
fn fade_of(index: u8) -> [Vec<[[u32; TICK]; 2]>; 2] {
    const START: usize = 10;
    let mut rack = Rack::at(index, Some(&DISTORTION));
    for other in InsertIndex::all().filter(|other| other.number() != index) {
        let change = PatchChange::Module(Place::Insert(other), Some(&FILTER));
        rack.modulation.apply(&change).unwrap();
    }
    rack.set(1, Norm::HALF);
    rack.set(2, Norm::saturating(30_000));
    rack.process([[0.0; TICK]; 2]);
    let mut distortion = Distortion::new(Drive::new(rack.value(1)).unwrap());
    let mut gain = StereoGain::new(rack.value(2), rack.value(2));
    let mut filter = None;
    let mut fade = Crossfade::new();
    let mut sounds = [Vec::new(), Vec::new()];
    for tick in 0..START + FADE_TICKS + 5 {
        if tick == START {
            rack.load(Some(&FILTER));
            strong_filter(&mut rack, 2);
        }
        if tick == START + 3 {
            rack.set(2, Norm::saturating(16_000));
        }
        let input = tone(110.0, 0.1, tick);
        sounds[0].push(bits(rack.process(input)));

        let [mut left, mut right] = input;
        distortion.process(&mut left, &mut right);
        gain.process(&mut left, &mut right);
        if tick >= START {
            let old = [left, right];
            [left, right] = input;
            let cutoff = Cutoff::new(rack.value(2)).unwrap();
            let resonance = Resonance::new(rack.value(3)).unwrap();
            let filter = filter.get_or_insert_with(|| Filter::new(Output::High, cutoff, resonance));
            filter.set(Output::High, cutoff, resonance);
            filter.process(&mut left, &mut right);
            fade.process(&old, &mut left, &mut right);
        }
        sounds[1].push(bits([left, right]));
    }
    sounds
}

#[test]
fn a_fade_gives_the_bits_of_its_kernels_in_each_slot() {
    for index in [0, 2] {
        let [slot, kernels] = fade_of(index);
        for (tick, (slot, kernels)) in slot.iter().zip(&kernels).enumerate() {
            assert_eq!(slot, kernels, "slot {index}, tick {tick}");
        }
    }
}

/// A low shelf of 200 Hz with 12 dB.
fn low_boost(rack: &mut Rack) {
    rack.set(1, Norm::saturating(8802));
    rack.set(2, Norm::saturating(27_307));
}

#[test]
fn an_equalizer_hears_the_signal_for_one_fade_before_it_is_heard() {
    const START: usize = 10;
    for is_same_kind in [false, true] {
        let mut old = Rack::new(Some(if is_same_kind { &EQ } else { &DISTORTION }));
        old.set(1, Norm::HALF);
        old.set(2, Norm::saturating(30_000));
        let mut rack = Rack::new(old.modulation.patch().module(Place::Insert(old.index)));
        rack.set(1, Norm::HALF);
        rack.set(2, Norm::saturating(30_000));
        let mut new = Rack::new(Some(&EQ));
        low_boost(&mut new);
        let mut fade = Crossfade::new();
        for tick in 0..START + 2 * FADE_TICKS + 10 {
            if tick == START {
                rack.load(Some(&EQ));
                low_boost(&mut rack);
            }
            let input = tone(110.0, 0.1, tick);
            let mut expected = old.process(input);
            if tick >= START {
                let [mut left, mut right] = new.process(input);
                if tick >= START + FADE_TICKS {
                    fade.process(&expected, &mut left, &mut right);
                    expected = [left, right];
                }
            }
            assert_eq!(bits(rack.process(input)), bits(expected), "tick {tick}");
        }
    }
}

#[test]
fn a_change_while_an_equalizer_waits_follows_after_its_fade() {
    let mut rack = Rack::new(None);
    let mut filter = Rack::new(Some(&FILTER));
    strong_filter(&mut filter, 2);
    rack.process(tone(110.0, 0.0, 0));
    rack.load(Some(&EQ));
    low_boost(&mut rack);
    for tick in 1..60 {
        if tick == 4 {
            rack.load(Some(&FILTER));
            strong_filter(&mut rack, 2);
        }
        let input = tone(110.0, 0.0, tick);
        let output = bits(rack.process(input));
        let is_plain = tick <= FADE_TICKS;
        assert_eq!(output == bits(input), is_plain, "tick {tick}");
        if tick > 2 * FADE_TICKS {
            let is_over = tick > 3 * FADE_TICKS;
            let filtered = bits(filter.process(input));
            assert!(!is_over || output == filtered, "tick {tick}");
        }
    }
}

#[test]
fn a_new_effect_of_the_same_kind_follows_when_a_fade_has_ended() {
    let mut rack = Rack::new(None);
    let mut last = Rack::new(Some(&FILTER));
    strong_filter(&mut last, 2);
    rack.process(tone(110.0, 0.0, 0));
    for tick in 1..40 {
        if [1, 3, 5].contains(&tick) {
            rack.load(Some(&FILTER));
            strong_filter(&mut rack, if tick == 5 { 2 } else { 0 });
        }
        let input = tone(110.0, 0.0, tick);
        let output = bits(rack.process(input));
        if tick > FADE_TICKS {
            let expected = bits(last.process(input));
            assert_eq!(output == expected, tick > 2 * FADE_TICKS, "tick {tick}");
        }
    }
}

/// The threshold is -40 dBFS, the ratio 4, and the makeup gain 24 dB. A constant peak of
/// 0.9 then comes out at -6.7 dBFS.
#[test]
fn a_compressor_that_is_switched_on_does_not_raise_a_loud_tone_first() {
    let mut rack = Rack::new(Some(&COMPRESSOR));
    rack.set(1, Norm::saturating(10_923));
    rack.set(6, Norm::ONE);
    rack.switch(false);
    let mut loudest = 0.0_f32;
    for tick in 0..600 {
        if tick == 100 {
            rack.switch(true);
        }
        let output = rack.process(tone(110.0, 0.25, tick));
        if tick >= 100 + FADE_TICKS {
            loudest = output[0]
                .iter()
                .fold(loudest, |loudest, sample| loudest.max(sample.abs()));
        }
    }
    println!("the loudest sample is {loudest}");
    assert!(loudest < 0.6, "{loudest}");
}

/// The attack takes 200 ms.
#[test]
fn a_gate_that_is_switched_on_during_a_loud_tone_leaves_no_hole() {
    let mut rack = Rack::new(Some(&GATE));
    rack.set(1, Norm::saturating(24_576));
    rack.set(3, Norm::ONE);
    rack.switch(false);
    for tick in 0..600 {
        if tick == 100 {
            rack.switch(true);
        }
        let input = tone(110.0, 0.0, tick);
        assert_eq!(bits(rack.process(input)), bits(input), "tick {tick}");
    }
}

#[test]
fn a_slot_without_an_effect_leaves_the_signal_as_it_is() {
    let mut empty = Rack::new(None);
    let mut off = Rack::new(Some(&DISTORTION));
    off.set(1, Norm::ONE);
    off.switch(false);
    for tick in 0..20 {
        let input = tone(110.0, 0.0, tick);
        assert_eq!(bits(empty.process(input)), bits(input));
        assert_eq!(bits(off.process(input)), bits(input));
    }
}

#[test]
fn a_switch_takes_one_fade_and_then_costs_nothing() {
    let mut rack = Rack::new(Some(&FILTER));
    strong_filter(&mut rack, 2);
    for tick in 0..20 {
        rack.process(tone(110.0, 0.0, tick));
    }
    rack.switch(false);
    for tick in 20..20 + FADE_TICKS - 1 {
        let input = tone(110.0, 0.0, tick);
        assert_ne!(bits(rack.process(input)), bits(input), "tick {tick}");
    }
    let last = rack.process(tone(110.0, 0.0, 19 + FADE_TICKS));
    let input = tone(110.0, 0.0, 19 + FADE_TICKS);
    assert_eq!(last[0][TICK - 1].to_bits(), input[0][TICK - 1].to_bits());
    for tick in 40..60 {
        let input = tone(110.0, 0.0, tick);
        assert_eq!(bits(rack.process(input)), bits(input), "tick {tick}");
    }
}

/// Changes a rack while it plays a sine, and returns the energy that the event adds.
fn click_of(hertz: f64, phase: f64, make: &dyn Fn() -> Rack, event: &dyn Fn(&mut Rack)) -> f64 {
    const LEAD: usize = 256;
    let play = |is_changed: bool| -> Vec<f64> {
        let mut rack = make();
        let mut sound = Vec::new();
        for tick in 0..LEAD + WINDOW / TICK {
            if is_changed && tick == LEAD {
                event(&mut rack);
            }
            let [left, _] = rack.process(tone(hertz, phase, tick));
            sound.extend(left.map(f64::from));
        }
        let start = LEAD * TICK - WINDOW / 2;
        sound[start..start + WINDOW].to_vec()
    };
    click(&play(false), &play(true))
}

#[test]
fn a_change_over_a_tick_fails_the_limit() {
    let mut worst = f64::NEG_INFINITY;
    for_each_phase(|hertz, phase| {
        let plain: Vec<f64> = (0..WINDOW / TICK)
            .flat_map(|tick| tone(hertz, phase, tick)[0].map(f64::from))
            .collect();
        let mut changed = plain.clone();
        for (passed, sample) in changed[WINDOW / 2..].iter_mut().enumerate() {
            *sample *= 1.0 - 0.5 * (to_f64(passed + 1) / to_f64(TICK)).min(1.0);
        }
        worst = worst.max(click(&plain, &changed));
    });
    assert!(worst > LIMIT + 10.0, "{worst} dB");
}

/// Calls `test` with 8 phases of a sine of 40 and of 55 Hz.
fn for_each_phase(mut test: impl FnMut(f64, f64)) {
    for hertz in [40.0, 55.0] {
        for step in 0..8 {
            test(hertz, f64::from(step) / 16.0);
        }
    }
}

#[test]
fn a_switch_of_the_filter_does_not_click() {
    for kind in 0..3 {
        for is_on in [false, true] {
            let make = || {
                let mut rack = Rack::new(Some(&FILTER));
                strong_filter(&mut rack, kind);
                rack.switch(!is_on);
                rack
            };
            let mut worst = f64::NEG_INFINITY;
            for_each_phase(|hertz, phase| {
                worst = worst.max(click_of(hertz, phase, &make, &|rack| rack.switch(is_on)));
            });
            println!("type {kind}, on is {is_on}: {worst:.1} dB");
            assert!(worst < LIMIT, "{worst} dB of type {kind}");
        }
    }
}

#[test]
fn a_change_of_the_type_of_the_filter_does_not_click() {
    for (old, new) in [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)] {
        let make = || {
            let mut rack = Rack::new(Some(&FILTER));
            strong_filter(&mut rack, old);
            rack
        };
        let mut worst = f64::NEG_INFINITY;
        for_each_phase(|hertz, phase| {
            let event = |rack: &mut Rack| rack.set(1, Norm::for_choice(new, 3));
            worst = worst.max(click_of(hertz, phase, &make, &event));
        });
        println!("from type {old} to {new}: {worst:.1} dB");
        assert!(worst < LIMIT, "{worst} dB from type {old} to {new}");
    }
}

#[test]
fn a_change_of_the_module_does_not_click() {
    let modules = [None, Some(&FILTER)];
    for (old, new) in [(0, 1), (1, 0)] {
        let make = || {
            let mut rack = Rack::new(modules[old]);
            if old == 1 {
                strong_filter(&mut rack, 0);
            }
            rack
        };
        for_each_phase(|hertz, phase| {
            let click = click_of(hertz, phase, &make, &|rack| {
                rack.load(modules[new]);
                if new == 1 {
                    strong_filter(rack, 0);
                }
            });
            assert!(click < LIMIT, "{click} dB from {old} at {hertz} Hz");
        });
    }
}

/// Each setting holds the parameters of a band. The peaks have a Q of 1. The last one clicks
/// at -39.5 dB if the equalizer hears the signal for only half a fade before its change.
#[test]
fn a_change_into_an_equalizer_with_usual_boosts_does_not_click() {
    let settings: [(&str, &[(u8, u16)]); 7] = [
        ("low shelf, 200 Hz, 6 dB", &[(1, 8802), (2, 21_845)]),
        ("low shelf, 200 Hz, 12 dB", &[(1, 8802), (2, 27_307)]),
        ("peak, 100 Hz, 6 dB", &[(3, 5011), (4, 21_845), (5, 16_384)]),
        ("peak, 200 Hz, 6 dB", &[(3, 8802), (4, 21_845), (5, 16_384)]),
        (
            "peak, 200 Hz, 12 dB",
            &[(3, 8802), (4, 27_307), (5, 16_384)],
        ),
        (
            "peak, 400 Hz, 12 dB",
            &[(3, 12_593), (4, 27_307), (5, 16_384)],
        ),
        (
            "peak, 550 Hz, 18 dB",
            &[(3, 14_336), (4, 32_768), (5, 16_384)],
        ),
    ];
    for (name, values) in settings {
        let set = |rack: &mut Rack| {
            for (number, value) in values {
                rack.set(*number, Norm::saturating(*value));
            }
        };
        for is_new in [true, false] {
            let make = || {
                let mut rack = Rack::new(if is_new { None } else { Some(&EQ) });
                if !is_new {
                    set(&mut rack);
                }
                rack
            };
            let mut worst = f64::NEG_INFINITY;
            for_each_phase(|hertz, phase| {
                worst = worst.max(click_of(hertz, phase, &make, &|rack| {
                    rack.load(if is_new { Some(&EQ) } else { None });
                    if is_new {
                        set(rack);
                    }
                }));
            });
            println!("{name}, into the equalizer is {is_new}: {worst:.1} dB");
            assert!(worst < LIMIT, "{worst} dB for {name}");
        }
    }
}

#[test]
fn a_change_into_the_distortion_has_no_jump() {
    let mut rack = Rack::new(None);
    let mut last = 0.0;
    let mut largest = 0.0_f32;
    for tick in 0..200 {
        if tick == 100 {
            rack.load(Some(&DISTORTION));
            rack.set(1, Norm::saturating(8_000));
        }
        let [left, _] = rack.process(tone(55.0, 0.0, tick));
        for sample in left {
            largest = largest.max((sample - last).abs());
            last = sample;
        }
    }
    assert!(largest < 0.06, "{largest}");
}

#[test]
fn the_newest_change_follows_when_a_fade_has_ended() {
    let mut rack = Rack::new(None);
    let mut wanted = Rack::new(Some(&FILTER));
    strong_filter(&mut wanted, 2);
    for tick in 0..10 {
        rack.process(tone(110.0, 0.0, tick));
    }
    rack.load(Some(&FILTER));
    strong_filter(&mut rack, 0);
    rack.process(tone(110.0, 0.0, 10));
    rack.load(Some(&DISTORTION));
    rack.set(1, Norm::ONE);
    rack.process(tone(110.0, 0.0, 11));
    rack.load(None);
    for tick in 12..10 + FADE_TICKS {
        let input = tone(110.0, 0.0, tick);
        assert_ne!(bits(rack.process(input)), bits(input), "tick {tick}");
    }
    for tick in 10 + FADE_TICKS..10 + 2 * FADE_TICKS {
        let input = tone(110.0, 0.0, tick);
        let output = rack.process(input);
        assert_ne!(bits(output), bits(input), "tick {tick}");
        assert!(output[0].iter().all(|sample| sample.abs() < 0.95));
    }
    for tick in 10 + 2 * FADE_TICKS..60 {
        let input = tone(110.0, 0.0, tick);
        assert_eq!(bits(rack.process(input)), bits(input), "tick {tick}");
    }
}

#[test]
fn a_sounding_effect_follows_each_of_its_parameters() {
    let cases = [
        (&FILTER, 1, Norm::for_choice(2, 3)),
        (&FILTER, 2, Norm::saturating(12_000)),
        (&FILTER, 3, Norm::saturating(20_000)),
        (&DISTORTION, 1, Norm::HALF),
        (&DISTORTION, 2, Norm::saturating(28_000)),
        (&EQ, 2, Norm::ONE),
        (&COMPRESSOR, 1, Norm::HALF),
        (&GATE, 2, Norm::saturating(28_000)),
        (&RING_MODULATOR, 2, Norm::HALF),
    ];
    for (module, number, value) in cases {
        let make = |is_set: bool| {
            let mut rack = Rack::new(Some(module));
            if module.kind() == FILTER.kind() {
                strong_filter(&mut rack, 0);
            } else if module.kind() == GATE.kind() {
                rack.set(1, Norm::ONE);
                rack.set(5, Norm::ZERO);
            }
            if is_set {
                rack.set(number, value);
            }
            rack
        };
        let (mut old, mut moved, mut target) = (make(false), make(false), make(true));
        let mut largest = 0.0_f32;
        for tick in 0..600 {
            if tick == 100 {
                moved.set(number, value);
            }
            let input = tone(110.0, 0.0, tick);
            let [old, moved, target] =
                [&mut old, &mut moved, &mut target].map(|rack| rack.process(input));
            if tick >= 500 {
                for ((old, moved), target) in old
                    .iter()
                    .flatten()
                    .zip(moved.iter().flatten())
                    .zip(target.iter().flatten())
                {
                    assert!((moved - target).abs() < 1e-3, "{moved} and not {target}");
                    largest = largest.max((old - target).abs());
                }
            }
        }
        assert!(largest > 0.05, "number {number} changes only {largest}");
    }
}

#[test]
fn a_leaving_effect_keeps_its_parameters() {
    let play = |is_moved: bool| {
        let mut rack = Rack::new(Some(&FILTER));
        strong_filter(&mut rack, 2);
        let mut sound = Vec::new();
        for tick in 0..40 {
            if tick == 20 {
                rack.switch(false);
            }
            if tick == 22 && is_moved {
                rack.set(2, Norm::ONE);
            }
            sound.push(bits(rack.process(tone(110.0, 0.0, tick))));
        }
        sound
    };
    assert_eq!(play(false), play(true));
}

#[test]
fn an_unknown_module_has_no_effect_and_counts_once_for_each_visit() {
    let mut rack = Rack::new(Some(&UNKNOWN));
    for tick in 0..10 {
        let input = tone(110.0, 0.0, tick);
        assert_eq!(bits(rack.process(input)), bits(input));
    }
    assert_eq!(rack.report.count(Fault::UnknownModule), 1);
    rack.load(Some(&FILTER));
    rack.process(tone(110.0, 0.0, 10));
    rack.load(Some(&UNKNOWN));
    rack.process(tone(110.0, 0.0, 11));
    rack.process(tone(110.0, 0.0, 12));
    assert_eq!(rack.report.count(Fault::UnknownModule), 2);
    rack.load(None);
    rack.process(tone(110.0, 0.0, 13));
    rack.load(Some(&UNKNOWN));
    rack.process(tone(110.0, 0.0, 14));
    assert_eq!(rack.report.count(Fault::UnknownModule), 3);
}

/// Every sample of the input is 4 or -4.
#[test]
fn random_changes_at_extreme_settings_stay_in_bounds() {
    const ALL_FADES: usize = 5 * FADE_TICKS;
    let mut quiet_ticks = 0;
    for seed in 1..80 {
        let mut random = Random::new(seed);
        let mut module = Some(ALL[0]);
        let mut rack = Rack::new(module);
        let mut limits = Vec::new();
        for tick in 0..600_usize {
            if random.below(12) == 0 {
                module = ALL.get(usize::from(random.byte_below(7))).copied();
                rack.load(module);
            }
            let count = module.map_or(0, |module| module.parameters().len());
            if count > 0 && random.below(2) == 0 {
                let ends = [Norm::ZERO, Norm::HALF, Norm::ONE];
                rack.set(
                    random.byte_below(u32::try_from(count).unwrap()),
                    ends[usize::from(random.byte_below(3))],
                );
            }
            limits.push(match module.map(ModuleDescriptor::kind) {
                Some(kind) if kind == EQ.kind() => 100_000.0,
                Some(kind) if [FILTER.kind(), COMPRESSOR.kind()].contains(&kind) => 1000.0,
                _ => 4.001,
            });
            let sounding = &limits[tick.saturating_sub(ALL_FADES)..];
            let limit = sounding.iter().copied().fold(0.0, f32::max);
            quiet_ticks += u32::from(limit < 5.0);
            let input = [[0; TICK]; 2]
                .map(|channel| channel.map(|_| if random.below(2) == 0 { 4.0 } else { -4.0 }));
            let output = rack.process(input);
            let is_fine = |sample: &f32| sample.is_finite() && sample.abs() < limit;
            assert!(
                output.iter().flatten().all(is_fine),
                "seed {seed}, tick {tick}, limit {limit}"
            );
        }
    }
    assert!(quiet_ticks > 500, "{quiet_ticks}");
}
