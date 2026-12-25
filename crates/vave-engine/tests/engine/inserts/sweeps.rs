use vave_engine::{COMPRESSOR, EQ, FILTER};
use vave_mod::{
    Access, Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, ModuleDescriptor, Norm,
    PatchChange, Place, Scope, SlotIndex, Source,
};

use super::{ALL, Rack, TICK, tone};
use crate::random::Random;

const SHAPE: u8 = 0;
const RATE: u8 = 1;
const SKEW: u8 = 4;

/// 20, 28, and 40 Hz.
const RATES: [u16; 3] = [30_030, 31_358, 32_768];

/// The ticks of 4 s.
const TICKS: usize = 5_513;

/// Moves a parameter of the effect with an LFO of the track. `shape` is one of its 4 shapes.
fn sweep(rack: &mut Rack, number: u8, depth: Amount, [shape, rate, skew]: [Norm; 3]) {
    let slot = SlotIndex::all().next().unwrap();
    let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
    let change = PatchChange::Slot(slot, Some(lfo));
    rack.modulation.apply(&change).unwrap();
    for (number, value) in [(SHAPE, shape), (RATE, rate), (SKEW, skew)] {
        let parameter = rack.modulation.patch().parameter(Place::Slot(slot), number);
        let change = PatchChange::Base(parameter.unwrap(), value);
        rack.modulation.apply(&change).unwrap();
    }
    let place = Place::Insert(rack.index);
    let target = rack.modulation.patch().parameter(place, number).unwrap();
    let connection = Connection::new(Source::Slot(slot), target, depth);
    let change = PatchChange::Connection(ConnectionIndex::new(0).unwrap(), Some(connection));
    rack.modulation.apply(&change).unwrap();
}

/// Returns the largest sample of a sound of 4 s.
fn loudest(rack: &mut Rack) -> f32 {
    let mut loudest = 0.0_f32;
    for tick in 0..TICKS {
        for sample in rack.process(tone(110.0, 0.0, tick)).as_flattened() {
            assert!(sample.is_finite(), "tick {tick}, frame of {TICK}: {sample}");
            loudest = loudest.max(sample.abs());
        }
    }
    loudest
}

/// A square of 28.9 Hz with short pulses throws the first middle band from 40 Hz upwards.
#[test]
fn a_fast_square_on_the_frequency_of_a_band_keeps_the_equalizer_stable() {
    let mut rack = Rack::new(Some(&EQ));
    rack.set(3, Norm::ZERO);
    rack.set(4, Norm::ONE);
    rack.set(5, Norm::saturating(29_678));
    let square = Norm::for_choice(3, 4);
    sweep(
        &mut rack,
        3,
        Amount::new(15_041).unwrap(),
        [square, Norm::saturating(31_484), Norm::ZERO],
    );
    let loudest = loudest(&mut rack);
    println!("the loudest sample is {loudest}");
    assert!(loudest < 20.0, "{loudest}");
}

/// Each LFO throws the frequency over its whole range.
#[test]
fn a_square_on_the_frequency_of_any_band_keeps_the_equalizer_in_bounds() {
    let square = Norm::for_choice(3, 4);
    for number in [1, 3, 6, 9] {
        for gain in [Norm::ZERO, Norm::ONE] {
            for rate in RATES {
                let mut rack = Rack::new(Some(&EQ));
                rack.set(number, Norm::ZERO);
                rack.set(number + 1, gain);
                if [3, 6].contains(&number) {
                    rack.set(number + 2, Norm::ONE);
                }
                let shape = [square, Norm::saturating(rate), Norm::saturating(16_384)];
                sweep(&mut rack, number, Amount::ONE, shape);
                let loudest = loudest(&mut rack);
                assert!(loudest < 20.0, "{loudest} for parameter {number}");
            }
        }
    }
}

/// Returns the largest sample that a module may give for a tone with a peak of 0.9. Only an
/// equalizer raises a sound without a limit of its own: four bands of 18 dB at one frequency
/// give 3,981 times the input. The makeup gain of a compressor reaches 24 dB.
fn limit_of(module: &ModuleDescriptor) -> f32 {
    let kind = module.kind();
    if kind == EQ.kind() {
        3600.0
    } else if kind == COMPRESSOR.kind() {
        14.4
    } else if kind == FILTER.kind() {
        20.0
    } else {
        1.0001
    }
}

#[test]
fn an_lfo_on_any_parameter_keeps_each_effect_in_bounds() {
    let mut random = Random::new(77);
    for module in ALL {
        for parameter in module.parameters() {
            if parameter.access() != Access::Modulated {
                continue;
            }
            for _ in 0..3 {
                let mut value = || Norm::saturating(u16::try_from(random.below(32_769)).unwrap());
                let mut rack = Rack::new(Some(module));
                for other in module.parameters().iter().skip(1) {
                    rack.set(other.number(), value());
                }
                let lfo = [value(), value(), value()];
                sweep(&mut rack, parameter.number(), Amount::ONE, lfo);
                let loudest = loudest(&mut rack);
                println!("{:?}, {}: {loudest}", module.kind(), parameter.name());
                assert!(
                    loudest <= limit_of(module),
                    "{loudest} for {}",
                    parameter.name()
                );
            }
        }
    }
}
