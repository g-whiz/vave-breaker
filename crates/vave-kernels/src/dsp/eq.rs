use core::hint::black_box;

use vave_dsp::{
    RangeError,
    eq::{BandFrequency, Eq, Gain, Peak, Quality, Shelf},
};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "eq",
    set_up,
    (2560, 0x11f9_8dae_afa1_ce75),
)];

fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let (Ok(low), Ok(first), Ok(second), Ok(high)) = (
        shelf(120.0, 6.0),
        peak(500.0, -9.0, 1.5),
        peak(2500.0, 4.5, 0.7),
        shelf(8000.0, -3.0),
    ) else {
        return;
    };
    let mut kernel = Eq::new(low, first, second, high);
    drive(&mut |left, right| kernel.process(left, right));
}

fn shelf(hertz: f32, decibels: f32) -> Result<Shelf, RangeError> {
    Ok(Shelf::new(
        BandFrequency::new(black_box(hertz))?,
        Gain::new(black_box(decibels))?,
    ))
}

fn peak(hertz: f32, decibels: f32, quality: f32) -> Result<Peak, RangeError> {
    Ok(Peak::new(
        BandFrequency::new(black_box(hertz))?,
        Gain::new(black_box(decibels))?,
        Quality::new(black_box(quality))?,
    ))
}
