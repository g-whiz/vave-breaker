//! Checks one device image in the emulator from the command line.

#![forbid(unsafe_code)]

use core::iter::{self, zip};
use std::{
    env, fs,
    io::{self, Write},
    process::ExitCode,
};

use vave_emulator_runner::{
    BlockCost, Cost, CostFigure, ImageCost, Package, RamTimingCheck, SILENT_FRAMES, StopAt,
    TONE_FRAMES, check_block, check_prototype, check_ram_reader, check_ram_timing, check_recovery,
    check_results, check_tone, compare_cost_table, describe_log, emulator_package,
    holds_log_register, largest_stages, measure_cost, record, report_ram_timing,
};
use vave_kernels::{BLOCK_FRAMES, RESULTS_END, TONE_LINE, load::Stage};
use vave_ram_timing::{CASES, FIRST_COMMAND, IMAGE_START, RESULT_WORDS, RESULTS_START, Results};

const USAGE: &str = "usage: vave-emulator-runner CHECK IMAGE ...
       vave-emulator-runner package PACKAGE OUTPUT
       vave-emulator-runner emulator-package IMAGE OUTPUT
       vave-emulator-runner ram-timing-estimate PROGRAM OUTPUT
       vave-emulator-runner ram-timing-executed PROGRAM OUTPUT
       vave-emulator-runner ram-timing-arguments

Boots device images, each the raw contents of the application flash, in the
FM-1 emulator and checks what they do. CHECK is one of:
  tone IMAGE      both channels play the test tone, the log is empty, and the
                  image does not hold the address of the log register
  tone-with-log IMAGE
                  both channels play the test tone, and the log names it
  silence IMAGE   both channels play only silence, the log is empty, and the
                  image does not hold the address of the log register
  results IMAGE   the kernel results in the log match those of this computer
  cost IMAGE      an estimate of the cycles that each block of the full load and
                  of the modulation takes, without misses of the caches,
                  and the largest cost of each stage in any block
  cost-table IMAGE
                  the costs with which the engine plans a block match the
                  estimates for this image
  prototype IMAGE the interface starts, answers keys on every screen that the
                  script opens, plays its song in time, and stops
  recovery RELEASE TEST
                  the recovery core of a release build and of a test build
                  resets a build that hangs, asks for download mode when it
                  must, and does neither while the firmware runs
  recovery-block RELEASE TEST CORE
                  both builds hold the linked recovery core CORE, and the
                  parameters of their kind
  ram-reader PROGRAM
                  the program that reads RAM in download mode answers its
                  command within its limits, and leaves all else to the ROM
  ram-timing PROGRAM
                  the program that times instructions and kernels in download
                  mode uses only its own memory, TIMER4, and the cycle counter,
                  puts every register back, and ends each command in time
  ram-timing-report PROGRAM RESULTS
                  the results that a unit gave for PROGRAM, beside published
                  costs and the estimate for the same instructions
The check package boots nothing. It accepts a .fwsc package that holds one
application for the application area of the flash and nothing else, and writes
the application to OUTPUT, which the other checks can boot.
emulator-package packs IMAGE into a .fwsc file that the web version of the
emulator opens. Never install it on a unit.
ram-timing-estimate writes the results that PROGRAM would give if the lowest
estimate were right, in the form that ram-timing-report reads.
ram-timing-executed runs the check ram-timing, and writes the address of each
instruction that ran to OUTPUT, one in each line.
ram-timing-arguments prints the arguments with which the command run-ram of
M-Flasher loads the timing program, runs every case, and reads the results.
Exits 1 when a file fails the check, and 2 when one cannot be read or written.
";

const LIMIT_MS: u64 = 10_000;
const HOLDS_LOG_REGISTER: &str = "the image holds the address of the log register";

fn main() -> io::Result<ExitCode> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let Some((check, paths)) = arguments.split_first() else {
        return usage();
    };
    if check == "package" {
        return match paths {
            [package, output] => unpack(package, output),
            _ => usage(),
        };
    }
    if check == "emulator-package" {
        return match paths {
            [image, output] => pack_for_emulator(image, output),
            _ => usage(),
        };
    }
    if check == "ram-timing-estimate" {
        return match paths {
            [program, output] => write_estimate(program, output),
            _ => usage(),
        };
    }
    if check == "ram-timing-executed" {
        return match paths {
            [program, output] => write_executed(program, output),
            _ => usage(),
        };
    }
    if check == "ram-timing-arguments" {
        writeln!(io::stdout(), "{}", ram_timing_arguments())?;
        return Ok(ExitCode::SUCCESS);
    }
    let mut images = Vec::new();
    for path in paths {
        match fs::read(path) {
            Ok(image) => images.push(image),
            Err(error) => return file_error(path, &error),
        }
    }
    let outcome = match (check.as_str(), images.as_slice()) {
        ("tone", [image]) => tone_without_log(image),
        ("tone-with-log", [image]) => tone_with_log(image),
        ("silence", [image]) => silence(image),
        ("results", [image]) => results(image),
        ("cost", [image]) => cost(image),
        ("cost-table", [image]) => cost_table(image),
        ("prototype", [image]) => check_prototype(image)
            .map(|()| "answers its keys and plays in time".to_owned())
            .map_err(|error| error.to_string()),
        ("recovery", [release, test]) => recovery(release, test),
        ("recovery-block", [release, test, core]) => recovery_block(release, test, core),
        ("ram-reader", [program]) => ram_reader(program),
        ("ram-timing", [program]) => check_ram_timing(program)
            .map(|check| ram_timing(&check))
            .map_err(|error| error.to_string()),
        ("ram-timing-report", [program, results]) => ram_timing_report(program, results),
        _ => return usage(),
    };
    report(&paths.join(" "), outcome)
}

fn report(names: &str, outcome: Result<String, String>) -> io::Result<ExitCode> {
    match outcome {
        Ok(summary) => {
            writeln!(io::stdout(), "{names}: {summary}")?;
            Ok(ExitCode::SUCCESS)
        }
        Err(reason) => {
            writeln!(io::stderr(), "{names}: rejected, {reason}")?;
            Ok(ExitCode::FAILURE)
        }
    }
}

fn usage() -> io::Result<ExitCode> {
    io::stderr().write_all(USAGE.as_bytes())?;
    Ok(ExitCode::from(2))
}

fn file_error(path: &str, error: &io::Error) -> io::Result<ExitCode> {
    writeln!(io::stderr(), "{path}: {error}")?;
    Ok(ExitCode::from(2))
}

fn unpack(path: &str, output: &str) -> io::Result<ExitCode> {
    let file = match fs::read(path) {
        Ok(file) => file,
        Err(error) => return file_error(path, &error),
    };
    let package = match Package::parse(&file) {
        Ok(package) => package,
        Err(error) => return report(path, Err(error.to_string())),
    };
    if let Err(error) = fs::write(output, package.application()) {
        return file_error(output, &error);
    }
    let written = package.written();
    let summary = format!(
        "{}, writes {:#07x}..{:#07x} of the flash, with an application of {} bytes",
        package.identity(),
        written.start,
        written.end,
        package.application().len()
    );
    report(path, Ok(summary))
}

fn pack_for_emulator(path: &str, output: &str) -> io::Result<ExitCode> {
    let image = match fs::read(path) {
        Ok(image) => image,
        Err(error) => return file_error(path, &error),
    };
    if let Err(error) = fs::write(output, emulator_package(&image)) {
        return file_error(output, &error);
    }
    Ok(ExitCode::SUCCESS)
}

fn ram_timing_arguments() -> String {
    let calls: Vec<String> = zip(CASES, FIRST_COMMAND..)
        .flat_map(|(case, command)| {
            iter::repeat_n(format!("--call {command:04X}"), case.commands() as usize)
        })
        .collect();
    format!(
        "--addr 0x{IMAGE_START:08X} {} --read 0x{RESULTS_START:08X}:{}",
        calls.join(" "),
        4 * RESULT_WORDS
    )
}

fn write_executed(path: &str, output: &str) -> io::Result<ExitCode> {
    let program = match fs::read(path) {
        Ok(program) => program,
        Err(error) => return file_error(path, &error),
    };
    let check = match check_ram_timing(&program) {
        Ok(check) => check,
        Err(error) => return report(path, Err(error.to_string())),
    };
    let addresses = check
        .executed()
        .iter()
        .map(|address| format!("{address:#010x}\n"));
    if let Err(error) = fs::write(output, addresses.collect::<String>()) {
        return file_error(output, &error);
    }
    report(path, Ok(ram_timing(&check)))
}

fn write_estimate(path: &str, output: &str) -> io::Result<ExitCode> {
    let program = match fs::read(path) {
        Ok(program) => program,
        Err(error) => return file_error(path, &error),
    };
    let check = match check_ram_timing(&program) {
        Ok(check) => check,
        Err(error) => return report(path, Err(error.to_string())),
    };
    let [low, _, _] = check.estimates();
    if let Err(error) = fs::write(output, low.to_bytes()) {
        return file_error(output, &error);
    }
    report(path, Ok(format!("wrote the lowest estimate to {output}")))
}

fn recovery(release: &[u8], test: &[u8]) -> Result<String, String> {
    let scenarios = check_recovery(release, test).map_err(|error| error.to_string())?;
    Ok(format!("{scenarios} recovery scenarios went as expected"))
}

fn recovery_block(release: &[u8], test: &[u8], core: &[u8]) -> Result<String, String> {
    check_block(release, test, core).map_err(|error| error.to_string())?;
    Ok(format!(
        "the same recovery core of {} bytes, with the parameters of each build",
        core.len()
    ))
}

fn ram_reader(program: &[u8]) -> Result<String, String> {
    let commands = check_ram_reader(program).map_err(|error| error.to_string())?;
    Ok(format!("{commands} commands went as expected"))
}

fn ram_timing(check: &RamTimingCheck) -> String {
    let [longest, load] = [check.longest_command(), check.longest_command_of_load()];
    format!(
        "every command went as expected, the longest takes {} cycles by the high estimate and {} by the calibrated one, the longest of a load {} and {}, all of them together at most {:.1} s at 48 MHz, and {} bytes of the stack are used",
        longest.high,
        longest.calibrated,
        load.high,
        load.calibrated,
        check.seconds(),
        check.stack_bytes()
    )
}

fn ram_timing_report(program: &[u8], results: &[u8]) -> Result<String, String> {
    let check = check_ram_timing(program).map_err(|error| error.to_string())?;
    let results = Results::parse(results).ok_or("the results have another layout")?;
    let report = report_ram_timing(&results, check.estimates());
    if report.problems().is_empty() {
        Ok(format!("\n{report}"))
    } else {
        Err(format!("{}\n{report}", report.problems().join(", ")))
    }
}

fn silence(image: &[u8]) -> Result<String, String> {
    if holds_log_register(image) {
        return Err(HOLDS_LOG_REGISTER.to_owned());
    }
    let recording = record(image, StopAt::Frames(SILENT_FRAMES + TONE_FRAMES), LIMIT_MS)
        .map_err(|error| error.to_string())?;
    if !recording.log().is_empty() {
        return Err(format!("found a {}", describe_log(recording.log())));
    }
    match recording.frames().iter().position(|frame| *frame != [0; 2]) {
        None => Ok(format!("{} silent frames", recording.frames().len())),
        Some(frame) => Err(format!("frame {frame} is not silent")),
    }
}

fn tone_without_log(image: &[u8]) -> Result<String, String> {
    if holds_log_register(image) {
        return Err(HOLDS_LOG_REGISTER.to_owned());
    }
    tone(image, "")
}

fn tone_with_log(image: &[u8]) -> Result<String, String> {
    tone(image, &format!("{TONE_LINE}\n"))
}

fn tone(image: &[u8], expected_log: &str) -> Result<String, String> {
    let stop = StopAt::Frames(SILENT_FRAMES + TONE_FRAMES);
    let recording = record(image, stop, LIMIT_MS).map_err(|error| error.to_string())?;
    let log = describe_log(recording.log());
    if String::from_utf8_lossy(recording.log()).trim_end_matches('\0') != expected_log {
        return Err(format!("expected the log {expected_log:?}, found a {log}"));
    }
    let [left, right] =
        check_tone(recording.frames()).map_err(|error| format!("{error}, {log}"))?;
    Ok(format!("left {left}, right {right}, {log}"))
}

fn cost(image: &[u8]) -> Result<String, String> {
    let costs = measure_cost(image, LIMIT_MS).map_err(|error| error.to_string())?;
    let mut lines = vec![format!(
        "estimated cycles of the slowest block of 128 frames, and the largest calibrated ones of each stage in any block\n{:<26} {:>12} {:>9} {:>9} {:>10} {:>9} {:>7} {:>8} {:>7} {:>6} {:>10}",
        "kernel",
        "instructions",
        "low",
        "high",
        "calibrated",
        "of jumps",
        "waits",
        "branches",
        "calls",
        "lines",
        "largest"
    )];
    for (name, blocks) in costs.loads() {
        let Some(slowest) = blocks.iter().max_by_key(|block| block.total().cycles()) else {
            continue;
        };
        let largest = largest_stages(blocks.iter().map(BlockCost::stages));
        if largest.len() < 2 {
            lines.push(block_line(name, slowest));
            continue;
        }
        let sum: u64 = largest.iter().map(|(_, cycles)| cycles).sum();
        lines.push(format!("{} {sum:>10}", block_line(name, slowest)));
        lines.extend(stages(slowest, &largest));
        if let Some(fastest) = blocks.iter().min_by_key(|block| block.total().cycles()) {
            lines.push(block_line("  (fastest block)", fastest));
        }
    }
    lines.extend(decoders(&costs));
    lines.extend(store_calls(&costs));
    Ok(lines.join("\n"))
}

/// Compares the costs with which the engine plans a block with those of the image.
fn cost_table(image: &[u8]) -> Result<String, String> {
    let costs = measure_cost(image, LIMIT_MS).map_err(|error| error.to_string())?;
    let figures = compare_cost_table(&costs.cycles()).map_err(|error| error.to_string())?;
    let mut lines = vec![format!(
        "cycles of a block in the table of the engine, and by the calibrated estimate\n{:<36} {:>7} {:>8}  {:>18}",
        "part", "table", "estimate", "allowed"
    )];
    lines.extend(figures.iter().map(ToString::to_string));
    let text = lines.join("\n");
    if figures.iter().all(CostFigure::is_right) {
        Ok(text)
    } else {
        Err(text)
    }
}

/// Describes what the functions of the project store take in each of its kernels.
fn store_calls(costs: &ImageCost) -> Vec<String> {
    let title =
        "estimated cycles and stack of the project store, with the stack in bytes below the caller";
    let header = format!(
        "\n{title}\n{:<26} {:>6} {:>12} {:>12} {:>12} {:>6}",
        "kernel and function", "calls", "slowest low", "calibrated", "all calls", "stack"
    );
    let lines = costs.calls().iter().map(|call| {
        let [low, _] = call.slowest().cycles();
        format!(
            "{:<26} {:>6} {low:>12} {:>12} {:>12} {:>6}",
            format!("{} {:?}", call.kernel(), call.function()),
            call.calls(),
            call.slowest().calibrated_cycles(),
            call.total().calibrated_cycles(),
            call.stack()
        )
    });
    [header].into_iter().chain(lines).collect()
}

/// Describes what a decoder takes for each frame of a median block, in which it does not
/// start anew. `empty` shows what the input and the results take.
fn decoders(costs: &ImageCost) -> Vec<String> {
    let median = |kernel: &str| {
        let (_, blocks) = costs.kernels().iter().find(|(name, _)| *name == kernel)?;
        let mut blocks = blocks.clone();
        blocks.sort_by_key(Cost::calibrated_cycles);
        let median = blocks.get(blocks.len() / 2)?;
        let [low, high] = median.cycles();
        Some([low, high, median.calibrated_cycles()])
    };
    let Some(empty) = median("empty") else {
        return Vec::new();
    };
    let title = "estimated cycles of a decoder for each frame, without the start of a sound";
    let header = format!(
        "\n{title}\n{:<26} {:>12} {:>9} {:>10}",
        "kernel", "low", "high", "calibrated"
    );
    let decoders = [
        "decoder-slow",
        "decoder-3-bit-slow",
        "decoder",
        "decoder-3-bit",
    ];
    let lines = decoders.iter().filter_map(|name| {
        let cycles = median(name)?;
        let [low, high, calibrated] = [0, 1, 2].map(|figure| {
            let tenths = cycles[figure].saturating_sub(empty[figure]) * 10 / BLOCK_FRAMES as u64;
            format!("{}.{}", tenths / 10, tenths % 10)
        });
        Some(format!("{name:<26} {low:>12} {high:>9} {calibrated:>10}"))
    });
    [header].into_iter().chain(lines).collect()
}

/// Describes the stages of a block, each with its largest cost in any block.
fn stages(block: &BlockCost, largest: &[(Stage, u64)]) -> Vec<String> {
    let describe = |(stage, cycles): &(Stage, u64)| {
        let mut stages = block.stages().iter();
        let cost = stages.find(|(known, _)| known == stage);
        let cost = cost.map_or_else(Cost::default, |(_, cost)| *cost);
        format!(
            "{} {:>6} {cycles:>10}",
            line(&format!("  {stage:?}"), &cost),
            ""
        )
    };
    largest.iter().map(describe).collect()
}

fn block_line(name: &str, block: &BlockCost) -> String {
    format!("{} {:>6}", line(name, &block.total()), block.code_lines())
}

fn line(name: &str, cost: &Cost) -> String {
    let [low, high] = cost.cycles();
    format!(
        "{name:<26} {:>12} {low:>9} {high:>9} {:>10} {:>9} {:>7} {:>8} {:>7}",
        cost.instructions(),
        cost.calibrated_cycles(),
        cost.jump_cycles(),
        cost.waits(),
        cost.taken_branches(),
        cost.calls()
    )
}

fn results(image: &[u8]) -> Result<String, String> {
    let end = RESULTS_END.map(u32::to_le_bytes);
    let stop = StopAt::LogEnd(end.as_flattened());
    let recording = record(image, stop, LIMIT_MS).map_err(|error| error.to_string())?;
    let counts = check_results(recording.log()).map_err(|error| error.to_string())?;
    let total: usize = counts.iter().map(|(_, count)| count).sum();
    Ok(format!(
        "{total} results match bit for bit, {}",
        counts
            .map(|(kernel, count)| format!("{kernel} {count}"))
            .join(", ")
    ))
}
