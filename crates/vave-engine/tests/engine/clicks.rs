use core::{f64::consts::TAU, ops::Range};

pub(crate) const SAMPLE_RATE: f64 = 24_000_000.0 / 544.0;

/// The frames that the measure reads, of which the event is in the middle.
pub(crate) const WINDOW: usize = 2048;

/// The most energy that an event may put between 500 Hz and 2 kHz, in decibels relative to
/// all energy.
pub(crate) const LIMIT: f64 = -44.5;

/// Returns the energy that an event adds from 500 Hz to 2 kHz, in decibels relative to all
/// energy of the sound with the event. A Hann window weights both.
pub(crate) fn click(without: &[f64], with: &[f64]) -> f64 {
    let (added, _) = energies(&difference(without, with));
    let (_, all) = energies(with);
    10.0 * (added / all).log10()
}

/// Returns the energy from 500 Hz to 2 kHz, and all energy.
fn energies(signal: &[f64]) -> (f64, f64) {
    let circle: Vec<f64> = (0..WINDOW).map(|place| cosine(place, WINDOW)).collect();
    let weighted: Vec<f64> = signal
        .iter()
        .zip(&circle)
        .map(|(sample, cos)| sample * (0.5 - 0.5 * cos))
        .collect();
    let energy = |bin: usize| {
        let (mut real, mut imaginary) = (0.0, 0.0);
        for (place, sample) in weighted.iter().enumerate() {
            real += sample * circle[place * bin % WINDOW];
            imaginary += sample * circle[(place * bin + WINDOW / 4) % WINDOW];
        }
        real * real + imaginary * imaginary
    };
    let band: Range<f64> = 500.0..2000.0;
    let bin_width = SAMPLE_RATE / to_f64(WINDOW);
    let of_band: f64 = (0..=WINDOW / 2)
        .filter(|bin| band.contains(&(to_f64(*bin) * bin_width)))
        .map(energy)
        .sum();
    let squares: f64 = weighted.iter().map(|sample| sample * sample).sum();
    let all = 0.5 * (to_f64(WINDOW) * squares + energy(0) + energy(WINDOW / 2));
    (of_band, all)
}

fn cosine(place: usize, length: usize) -> f64 {
    (TAU * to_f64(place) / to_f64(length)).cos()
}

pub(crate) fn to_f64(number: usize) -> f64 {
    f64::from(u32::try_from(number).unwrap())
}

fn difference(first: &[f64], second: &[f64]) -> Vec<f64> {
    first.iter().zip(second).map(|(a, b)| a - b).collect()
}
