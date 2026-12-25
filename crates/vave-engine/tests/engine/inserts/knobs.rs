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

/// Moves each knob except those in `left_out` by one step, up and down, from several places
/// in its range.
///
/// A level does not start at
/// silence, because the measure compares the click with a sound that is almost none.
///
/// No step may open or close the gate, which is a sound of its own.
fn assert_steps(module: &'static ModuleDescriptor, settings: &[(u8, u16)], left_out: &[u8]) {
    for parameter in module.parameters() {
        let number = parameter.number();
        if parameter.access() != Access::Modulated || left_out.contains(&number) {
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
        assert!(
            worst.is_finite() && worst < LIMIT,
            "{worst} dB of {}",
            parameter.name()
        );
    }
}

#[test]
fn a_step_of_a_knob_of_the_filter_does_not_click() {
    assert_steps(&FILTER, &[], &[]);
}

#[test]
fn a_step_of_a_knob_of_the_distortion_does_not_click() {
    assert_steps(&DISTORTION, &[], &[]);
}

#[test]
fn a_step_of_a_knob_of_the_equalizer_does_not_click() {
    assert_steps(&EQ, &[], &[]);
}

#[test]
fn a_step_of_a_knob_of_the_compressor_does_not_click() {
    assert_steps(&COMPRESSOR, &[], &[]);
}

/// A gate at rest ignores its times, and the other setting moves its gain all the time. No
/// step of the threshold changes the sound without opening or closing the gate.
#[test]
fn a_step_of_a_knob_of_the_gate_does_not_click() {
    let [floor, attack, hold, release] = [2, 3, 4, 5];
    let closed = [(1, 128)];
    assert_steps(&GATE, &closed, &[1, attack, hold, release]);
    let closing = [(1, 122), (floor, 0), (attack, 60), (hold, 0), (release, 40)];
    assert_steps(&GATE, &closing, &[1]);
}

/// The sound after a step of the frequency has another phase for good, and the difference is
/// no click.
#[test]
fn a_step_of_a_knob_of_the_ring_modulator_does_not_click() {
    assert_steps(&RING_MODULATOR, &[], &[1]);
}

const MODULES: [Option<&ModuleDescriptor>; 6] = [
    None,
    Some(&FILTER),
    Some(&EQ),
    Some(&COMPRESSOR),
    Some(&GATE),
    Some(&RING_MODULATOR),
];

/// Returns the loudest click of a change between two effects with the settings of
/// [`prepare`]. A gate is closed.
fn click_between(
    old: Option<&'static ModuleDescriptor>,
    new: Option<&'static ModuleDescriptor>,
) -> f64 {
    let enter = |rack: &mut Rack, module: Option<&'static ModuleDescriptor>| {
        rack.load(module);
        if let Some(module) = module {
            prepare(rack, module);
            if module.kind() == GATE.kind() {
                rack.set(1, position(128));
            }
        }
    };
    let make = || {
        let mut rack = Rack::new(None);
        enter(&mut rack, old);
        rack
    };
    let mut worst = f64::NEG_INFINITY;
    for_each_phase(|hertz, phase| {
        worst = worst.max(click_of(hertz, phase, &make, &|rack| enter(rack, new)));
    });
    worst
}

#[test]
fn a_change_of_the_type_does_not_click() {
    let name = |module: Option<&ModuleDescriptor>| module.map(ModuleDescriptor::kind);
    let mut worst = f64::NEG_INFINITY;
    for old in MODULES {
        for new in MODULES {
            if old == new {
                continue;
            }
            let click = click_between(old, new);
            println!("from {:?} to {:?}: {click:.1} dB", name(old), name(new));
            assert!(click.is_finite(), "{:?} to {:?}", name(old), name(new));
            worst = worst.max(click);
        }
    }
    println!("the loudest change has {worst:.1} dB");
    assert!(worst < LIMIT, "{worst} dB");
}

/// Each case holds the parameters of an effect before and after it enters the patch again.
#[test]
fn a_new_effect_of_the_same_kind_does_not_click() {
    type Settings = &'static [(u8, u16)];
    let cases: [(&str, &ModuleDescriptor, Settings, Settings); 8] = [
        ("EQ, low +18 dB", &EQ, &[], &[(2, 128)]),
        ("EQ, low +6 dB", &EQ, &[], &[(2, 85)]),
        ("EQ, low from +18 dB", &EQ, &[(2, 128)], &[]),
        ("EQ, low from +18 to -18 dB", &EQ, &[(2, 128)], &[(2, 0)]),
        ("compressor, makeup 12 dB", &COMPRESSOR, &[], &[(6, 64)]),
        (
            "ring modulator, mix 1",
            &RING_MODULATOR,
            &[(1, 0)],
            &[(1, 0), (2, 128)],
        ),
        ("filter", &FILTER, &[], &[(2, 24), (3, 32)]),
        ("gate, floor 1", &GATE, &[(1, 128)], &[(1, 128), (2, 128)]),
    ];
    for (name, module, before, after) in cases {
        let enter = |rack: &mut Rack, settings: Settings| {
            rack.load(Some(module));
            for (number, step) in settings {
                rack.set(*number, position(*step));
            }
        };
        let make = || {
            let mut rack = Rack::new(None);
            enter(&mut rack, before);
            rack
        };
        let mut worst = f64::NEG_INFINITY;
        for_each_phase(|hertz, phase| {
            worst = worst.max(click_of(hertz, phase, &make, &|rack| enter(rack, after)));
        });
        println!("{name}: {worst:.1} dB");
        assert!(worst.is_finite() && worst < LIMIT, "{worst} dB for {name}");
    }
}

/// The parameters are a threshold of -40 dBFS and a makeup gain of 24 dB.
#[test]
fn a_change_into_a_compressor_with_much_makeup_gain_does_not_click() {
    let mut worst = f64::NEG_INFINITY;
    let enter = |rack: &mut Rack| {
        rack.load(Some(&COMPRESSOR));
        rack.set(1, Norm::saturating(10_923));
        rack.set(6, Norm::ONE);
    };
    for_each_phase(|hertz, phase| {
        worst = worst.max(click_of(hertz, phase, &|| Rack::new(None), &enter));
    });
    println!("the loudest change has {worst:.1} dB");
    assert!(worst < LIMIT, "{worst} dB");
}
