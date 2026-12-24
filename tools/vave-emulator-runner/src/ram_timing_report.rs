use core::{fmt, iter::zip};

use vave_kernels::load::Stage;
use vave_ram_timing::{
    CASES, KNOWN_CYCLES, Measurement, Results, Spread, StageTimes, TIMER_MHZ, Work,
};

/// The frequency of the ROM, which counts only when the cycle counter stands still.
const ROM_MHZ: f64 = 48.0;

/// A sample of fewer ticks says too little about the ratio of the two clocks.
const LEAST_TICKS: f64 = 200.0;

/// The largest difference between two cases in the ratio of the clocks.
const RATIO_TOLERANCE: f64 = 0.01;

const STAGES: [Stage; Stage::COUNT] = [
    Stage::Modulation,
    Stage::Sampler,
    Stage::Drums,
    Stage::Synthesizer,
    Stage::Distortion,
    Stage::Compressor,
    Stage::Eq,
    Stage::Channel,
    Stage::Mix,
    Stage::Delay,
    Stage::Reverb,
    Stage::MasterEq,
    Stage::MasterCompressor,
    Stage::Limiter,
];

/// The times that a unit gave, beside published costs and the estimate for the same
/// instructions.
#[derive(Clone, Debug)]
pub struct TimingReport {
    lines: Vec<String>,
    problems: Vec<String>,
}

impl TimingReport {
    /// Returns what makes the results doubtful.
    #[must_use]
    pub fn problems(&self) -> &[String] {
        &self.problems
    }
}

impl fmt::Display for TimingReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.lines.join("\n"))
    }
}

/// The cycles of one sample in two ways, without what each sample costs itself.
#[derive(Clone, Copy)]
struct Cycles {
    counter: f64,
    timer: f64,
}

/// Compares `measured`, which a unit gave, with the lowest, the highest, and the
/// calibrated estimate of [`check_ram_timing`](crate::check_ram_timing) for the same program.
#[must_use]
pub fn report_ram_timing(measured: &Results, estimates: &[Results; 3]) -> TimingReport {
    let mut problems = Vec::new();
    let (mhz, is_counting) = frequency(measured, &mut problems);
    let [low, high, calibrated] = estimates.each_ref().map(cycles_by_counter);
    let own = cycles(measured, mhz);

    let mut lines = vec![
        format!(
            "processor clock {mhz:.2} MHz against TIMER4, TIMER4 control {:#x}, counter control {:#x} before the run",
            measured.header().timer_control,
            measured.header().counter_control
        ),
        format!(
            "{:<20} {:>16} {:>9} {:>9} {:>11} {:>9} {:>9} {:>10} {:>7} {:>9} {:>9}",
            "case",
            "unit",
            "counter",
            "timer",
            "published",
            "low",
            "high",
            "calibrated",
            "ratio",
            "smallest",
            "largest"
        ),
    ];
    let mut excess = None;
    for (index, case) in CASES.iter().enumerate() {
        let measurement = measured.measurements()[index];
        if measurement.samples == 0 {
            problems.push(format!("{} has not run", case.name));
            continue;
        }
        if measurement.digest != estimates[0].measurements()[index].digest {
            problems.push(format!(
                "{} gave another output than in the emulator",
                case.name
            ));
        }
        if matches!(case.work, Work::Load(_)) {
            continue;
        }
        let units = f64::from(case.units);
        let best = if is_counting {
            own[index].counter
        } else {
            own[index].timer
        };
        if case.name == "known-cycles" {
            excess = Some(best - units);
        }
        let published = case.published.map_or_else(String::new, |tenths| {
            let [low, high] = tenths.map(|cost| f64::from(cost) / 10.0);
            format!("{low}..{high}")
        });
        lines.push(format!(
            "{:<20} {:>16} {:>9.2} {:>9.2} {:>11} {:>9.2} {:>9.2} {:>10.2} {:>7.2} {:>9} {:>9}",
            case.name,
            case.unit,
            own[index].counter / units,
            own[index].timer / units,
            published,
            low[index] / units,
            high[index] / units,
            calibrated[index] / units,
            best / calibrated[index],
            measurement.cycles.smallest,
            measurement.cycles.largest,
        ));
    }
    lines.push(
        "counter, timer, low, high, and calibrated are cycles per unit. All but the first row leave out the first. ratio is the measured value divided by the calibrated one. smallest and largest are cycles of a whole sample."
            .to_owned(),
    );
    let clock = Clock { mhz, is_counting };
    lines.extend(load_lines(measured, estimates, clock));
    for (index, case) in CASES.iter().enumerate() {
        if let (Some(stages), Some(estimate)) = (measured.stages(index), estimates[2].stages(index))
        {
            lines.extend(stage_lines(
                case.name,
                measured.measurements()[index].samples,
                stages,
                estimate,
            ));
        }
    }
    lines.extend(fade_line(measured, &estimates[2], clock));
    lines.extend(branch_line(
        &own.iter()
            .map(|own| if is_counting { own.counter } else { own.timer })
            .collect::<Vec<_>>(),
    ));
    if let Some(added) = excess {
        let known = f64::from(KNOWN_CYCLES);
        lines.push(format!(
            "The sample of known length took {added:.0} cycles more than expected, or {:.2}% of {KNOWN_CYCLES}. The estimates contain no interrupts.",
            100.0 * added / known
        ));
    }
    TimingReport { lines, problems }
}

/// Takes a value from the samples of a case.
type Statistic<'a> = &'a dyn Fn(&Spread) -> f64;

/// The clock that tells the time of a sample.
#[derive(Clone, Copy)]
struct Clock {
    mhz: f64,
    is_counting: bool,
}

impl Clock {
    /// Returns the cycles of a value that `of` takes from the samples.
    fn cycles(self, case: &Measurement, of: impl Fn(&Spread) -> f64) -> f64 {
        if self.is_counting {
            of(&case.cycles)
        } else {
            of(&case.ticks) * self.mhz / f64::from(TIMER_MHZ)
        }
    }
}

/// Describes the blocks of each load. Each statistic of the measurement stands beside
/// the same one of the estimates.
fn load_lines(measured: &Results, estimates: &[Results; 3], clock: Clock) -> Vec<String> {
    let mut lines = vec![format!(
        "cycles of a whole block of each load\n{:<24} {:>8} {:>10} {:>10} {:>10} {:>10} {:>7}",
        "load", "of", "measured", "low", "high", "calibrated", "ratio"
    )];
    for (index, case) in CASES.iter().enumerate() {
        let measurement = &measured.measurements()[index];
        let (Some(stages), Some(expected)) = (measured.stages(index), estimates[2].stages(index))
        else {
            continue;
        };
        if measurement.samples == 0 {
            continue;
        }
        let blocks = f64::from(measurement.samples);
        let is_same_block = stages.slowest_block == expected.slowest_block;
        let statistics: [(&str, bool, Statistic<'_>); 3] = [
            ("slowest", is_same_block, &|of| f64::from(of.largest)),
            ("median", true, &|of| f64::from(of.median)),
            ("mean", true, &|of| f64::from(of.sum) / blocks),
        ];
        for (name, has_ratio, of) in statistics {
            let own = clock.cycles(measurement, of);
            let [low, high, calibrated] = estimates
                .each_ref()
                .map(|results| of(&results.measurements()[index].cycles));
            lines.push(format!(
                "{:<24} {name:>8} {own:>10.0} {low:>10.0} {high:>10.0} {calibrated:>10.0} {:>7}",
                case.name,
                ratio(has_ratio, own, calibrated),
            ));
        }
    }
    lines.push(
        "A ratio is the measured value divided by the calibrated one. It is missing where the slowest blocks have different numbers."
            .to_owned(),
    );
    lines
}

fn ratio(is_comparable: bool, measured: f64, calibrated: f64) -> String {
    if is_comparable {
        format!("{:.3}", measured / calibrated)
    } else {
        "-".to_owned()
    }
}

/// Describes the stages of a load, each in cycles of the counter.
fn stage_lines(
    name: &str,
    samples: u32,
    measured: &StageTimes,
    estimate: &StageTimes,
) -> Vec<String> {
    let mut lines = vec![format!(
        "{name}: cycles of each stage in the slowest block, which is block {} here and block {} by the calibrated estimate, and in the mean of {samples} blocks\n{:<20} {:>10} {:>10} {:>7} {:>10} {:>10} {:>7}",
        measured.slowest_block,
        estimate.slowest_block,
        "stage",
        "slowest",
        "calibrated",
        "ratio",
        "mean",
        "calibrated",
        "ratio"
    )];
    let is_same_block = measured.slowest_block == estimate.slowest_block;
    let blocks = f64::from(samples.max(1));
    for stage in STAGES {
        let place = stage as usize;
        if estimate.sums[place] == 0 {
            continue;
        }
        let [slowest, expected] =
            [measured, estimate].map(|times| f64::from(times.in_slowest_block[place]));
        let [mean, expected_mean] =
            [measured, estimate].map(|times| f64::from(times.sums[place]) / blocks);
        lines.push(format!(
            "  {:<18} {slowest:>10.0} {expected:>10.0} {:>7} {mean:>10.0} {expected_mean:>10.0} {:>7}",
            format!("{stage:?}"),
            ratio(is_same_block, slowest, expected),
            ratio(true, mean, expected_mean),
        ));
    }
    lines
}

/// Compares the full load with the one whose replaced hits end at once.
fn fade_line(measured: &Results, estimate: &Results, clock: Clock) -> Option<String> {
    let place = |name| CASES.iter().position(|case| case.name == name);
    let [with, without] = [place("load")?, place("load-without-fade")?];
    let slowest = |results: &Results, clock: Clock| {
        let [with, without] = [with, without]
            .map(|index| clock.cycles(&results.measurements()[index], |of| f64::from(of.largest)));
        with - without
    };
    let mean = |results: &Results| {
        let of = |index: usize| {
            let sum: f64 = results
                .stages(index)?
                .sums
                .iter()
                .map(|sum| f64::from(*sum))
                .sum();
            Some(sum / f64::from(results.measurements()[index].samples.max(1)))
        };
        Some(of(with)? - of(without)?)
    };
    let of_estimate = Clock {
        is_counting: true,
        ..clock
    };
    Some(format!(
        "What the replaced hits leave adds {:.0} cycles to the slowest block and {:.0} to the mean one, by the sums of the stages. The calibrated estimate gives {:.0} and {:.0}.",
        slowest(measured, clock),
        mean(measured)?,
        slowest(estimate, of_estimate),
        mean(estimate)?,
    ))
}

/// Compares the branches that change their direction with those that do not. `cycles`
/// holds those of a sample of each case.
fn branch_line(cycles: &[f64]) -> Option<String> {
    let of = |name| {
        let index = CASES.iter().position(|case| case.name == name)?;
        Some(cycles.get(index)? / f64::from(CASES[index].units))
    };
    let expected = f64::midpoint(of("branch-always")?, of("branch-never")?);
    Some(format!(
        "A branch taken in half of the passes costs {expected:.2} cycles per pass if its order does not matter. Alternating costs {:+.2} and random {:+.2} against that.",
        of("branch-alternating")? - expected,
        of("branch-random")? - expected
    ))
}

/// Returns the MHz of the processor from the ratio of the two clocks, and whether the
/// cycle counter ran.
fn frequency(results: &Results, problems: &mut Vec<String>) -> (f64, bool) {
    let ticks = by_mean(results, |case| case.ticks.sum);
    let cycles = by_mean(results, |case| case.cycles.sum);
    let long: Vec<(f64, f64)> = zip(cycles, ticks)
        .skip(1)
        .filter(|(_, ticks)| *ticks >= LEAST_TICKS)
        .collect();
    if long.is_empty() {
        problems.push("TIMER4 did not count, so only the cycle counter tells the time".to_owned());
        return (ROM_MHZ, true);
    }
    let ratios = long.iter().map(|(cycles, ticks)| cycles / ticks);
    let smallest = ratios.clone().fold(f64::INFINITY, f64::min);
    let largest = ratios.fold(0.0, f64::max);
    if largest <= 0.0 {
        problems.push("the cycle counter stood still, so only the timer tells the time, and its cycles assume 48 MHz".to_owned());
        return (ROM_MHZ, false);
    }
    if largest - smallest > RATIO_TOLERANCE * largest {
        problems.push(format!(
            "the two clocks disagree, with {smallest:.3} to {largest:.3} cycles for each tick"
        ));
    }
    let [cycles, ticks] = long
        .iter()
        .fold([0.0; 2], |[a, b], (cycles, ticks)| [a + cycles, b + ticks]);
    (cycles / ticks * f64::from(TIMER_MHZ), true)
}

/// Returns the mean of the samples of each case. It is finer than one tick, unlike
/// their median.
fn by_mean(results: &Results, sum: fn(&Measurement) -> u32) -> Vec<f64> {
    let means = results.measurements().iter();
    without_first(
        means
            .map(|case| f64::from(sum(case)) / f64::from(case.samples.max(1)))
            .collect(),
    )
}

fn cycles(results: &Results, mhz: f64) -> Vec<Cycles> {
    let per_tick = mhz / f64::from(TIMER_MHZ);
    zip(
        cycles_by_counter(results),
        by_mean(results, |case| case.ticks.sum),
    )
    .map(|(counter, ticks)| Cycles {
        counter,
        timer: ticks * per_tick,
    })
    .collect()
}

fn cycles_by_counter(results: &Results) -> Vec<f64> {
    let medians = results.measurements().iter();
    without_first(medians.map(|case| f64::from(case.cycles.median)).collect())
}

fn without_first(mut samples: Vec<f64>) -> Vec<f64> {
    if let Some((first, others)) = samples.split_first_mut() {
        for sample in others {
            *sample -= *first;
        }
    }
    samples
}
