use vave_engine::{COMPRESSOR, DISTORTION, EQ, FILTER, GATE, RING_MODULATOR};
use vave_mod::{Access, Curve, ModuleDescriptor, Norm};

use super::{LIMIT, Rack, click_of, for_each_phase};

/// The steps of a knob over the whole range.
const KNOB: u16 = 128;

fn position(step: u16) -> Norm {
    Norm::saturating(step * (32_768 / KNOB))
}

/// Settings at which each parameter changes a loud, low tone, and at which the effect adds no
/// tones of its own to the band of the measure, except the distortion.
fn prepare(rack: &mut Rack, module: &ModuleDescriptor) {
    let settings: &[(u8, u16)] = if module.kind() == FILTER.kind() {
        &[(2, 24), (3, 32)]
    } else if module.kind() == DISTORTION.kind() {
        &[(1, 40), (2, 110)]
    } else if module.kind() == EQ.kind() {
        &[
            (1, 10),
            (2, 80),
            (3, 5),
            (4, 30),
            (5, 80),
            (6, 20),
            (7, 100),
            (8, 40),
            (9, 100),
            (10, 90),
        ]
    } else if module.kind() == COMPRESSOR.kind() {
        &[(1, 80), (2, 70), (3, 32), (4, 40), (5, 40), (6, 32)]
    } else if module.kind() == GATE.kind() {
        &[(1, 100), (2, 100), (3, 0), (4, 20), (5, 20)]
    } else {
        &[(1, 6), (2, 128)]
    };
    for (number, step) in settings {
        rack.set(*number, position(*step));
    }
}

/// Moves each knob by one step, up and down, from several places in its range.
///
/// The frequency of the ring modulator is left out, because the sound after its step has
/// another phase for good, and the difference is no click. A level does not start at
/// silence, because the measure compares the click with a sound that is almost none.
///
/// No step opens or closes the gate, which is a sound of its own.
fn assert_steps(module: &'static ModuleDescriptor, settings: &[(u8, u16)]) {
    for parameter in module.parameters() {
        let number = parameter.number();
        let is_carrier = module.kind() == RING_MODULATOR.kind() && number == 1;
        if parameter.access() != Access::Modulated || is_carrier {
            continue;
        }
        let start = u16::from(matches!(parameter.curve(), Curve::Decibels { .. }));
        let mut worst = f64::NEG_INFINITY;
        for low in (start..KNOB).step_by(21) {
            let [from, to] = if low % 2 == 0 {
                [low, low + 1]
            } else {
                [low + 1, low]
            };
            let make = || {
                let mut rack = Rack::new(Some(module));
                prepare(&mut rack, module);
                for (number, step) in settings {
                    rack.set(*number, position(*step));
                }
                rack.set(number, position(from));
                rack
            };
            let event = |rack: &mut Rack| rack.set(number, position(to));
            for phase in [0.0, 0.125, 0.25, 0.375] {
                worst = worst.max(click_of(55.0, phase, &make, &event));
            }
        }
        println!("{}: {worst:.1} dB", parameter.name());
        assert!(worst < LIMIT, "{worst} dB of {}", parameter.name());
    }
}

#[test]
fn a_step_of_a_knob_of_the_filter_does_not_click() {
    assert_steps(&FILTER, &[]);
}

#[test]
fn a_step_of_a_knob_of_the_distortion_does_not_click() {
    assert_steps(&DISTORTION, &[]);
}

#[test]
fn a_step_of_a_knob_of_the_equalizer_does_not_click() {
    assert_steps(&EQ, &[]);
}

#[test]
fn a_step_of_a_knob_of_the_compressor_does_not_click() {
    assert_steps(&COMPRESSOR, &[]);
}

#[test]
fn a_step_of_a_knob_of_the_gate_does_not_click() {
    assert_steps(&GATE, &[]);
    let closed = [(1, 128)];
    assert_steps(&GATE, &closed);
}

#[test]
fn a_step_of_a_knob_of_the_ring_modulator_does_not_click() {
    assert_steps(&RING_MODULATOR, &[]);
}

#[test]
fn a_change_of_the_type_does_not_click() {
    let modules = [
        None,
        Some(&FILTER),
        Some(&EQ),
        Some(&COMPRESSOR),
        Some(&GATE),
        Some(&RING_MODULATOR),
    ];
    let mut worst = f64::NEG_INFINITY;
    for old in modules {
        for new in modules {
            if old == new {
                continue;
            }
            let make = || {
                let mut rack = Rack::new(old);
                if let Some(module) = old {
                    prepare(&mut rack, module);
                }
                rack
            };
            let event = |rack: &mut Rack| {
                rack.load(new);
                if let Some(module) = new {
                    prepare(rack, module);
                }
            };
            let mut worst_here = f64::NEG_INFINITY;
            for_each_phase(|hertz, phase| {
                worst_here = worst_here.max(click_of(hertz, phase, &make, &event));
            });
            let name = |module: Option<&ModuleDescriptor>| module.map(ModuleDescriptor::kind);
            println!(
                "from {:?} to {:?}: {worst_here:.1} dB",
                name(old),
                name(new)
            );
            worst = worst.max(worst_here);
        }
    }
    println!("the loudest change has {worst:.1} dB");
    assert!(worst < LIMIT, "{worst} dB");
}
