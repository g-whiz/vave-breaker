use core::f64::consts::FRAC_PI_2;
use std::{
    ffi::OsString,
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read as _, Write},
    os::unix::fs::MetadataExt as _,
    path::Path,
    process::{Command, Stdio},
};

use crate::{BLOCK_SAMPLES, Error, Format, Treble, Wav, encode, resample};

/// How to call the program.
pub const USAGE: &str = "\
usage: vave-samples [OPTION]... INPUT.wav OUTPUT

Turns a part of a WAV file into compressed samples. The channels are summed, and the
loudest sample of each part is set to -1 dBFS, so two parts of one recording lose their
relative level unless the player undoes the printed gain.

The rate moves by up to 2%, so that the samples fill their last block and a loop needs no
silence. For the breaks of the firmware, use --shaping 0.5. --pad keeps the rate and fills the last block with silence, for a sound that
does not loop. The program prints the exact rate and the number of samples.

OUTPUT must not exist, and it must not lie in a git repository that does not ignore it.

  --bits 3|4       bits of each sample (default 3)
  --rate HERTZ     sample rate, from 8000 to 48000 (default 22050)
  --start SECONDS  start of the part (default 0)
  --end SECONDS    end of the part (default: the end of the file)
  --fade SECONDS   fade at the end of the part, up to 0.5 (default 0.03)
  --pad            keep the rate and fill the last block with silence
  --shaping PART   noise moved from high to low frequencies, from 0 to 0.9 (default 0)
  --boost          raise the treble by what the player takes from it
  --force          replace OUTPUT if it exists
  --help           print this text
";

const LARGEST_FILE: u64 = 256 << 20;
/// The largest change of the rate that fills the last block, as a part of the rate.
const LARGEST_CHANGE: f64 = 0.02;
const SHORTEST_PART: f64 = 0.01;
const LONGEST_PART: f64 = 60.0;
/// The loudest sample that is encoded, -1 dBFS.
const PEAK: f64 = 0.891_250_938;
/// The peak below which a part counts as silent, -80 dBFS.
const SILENCE: f64 = 1e-4;

struct Options {
    format: Format,
    rate: f64,
    start: f64,
    end: Option<f64>,
    fade: f64,
    shaping: f64,
    treble: Treble,
    pad: bool,
    force: bool,
}

/// Runs the program with its arguments and prints the facts about the samples to
/// `output`.
///
/// # Errors
///
/// Returns an error if the arguments, the files, or the wanted part are not usable, and
/// writes no samples then. After [`Error::Print`], the samples are written.
pub fn run(arguments: &[OsString], output: &mut impl Write) -> Result<(), Error> {
    if arguments.iter().any(|argument| argument == "--help") {
        return output.write_all(USAGE.as_bytes()).map_err(Error::Print);
    }
    let (options, [input, target]) = parse(arguments).ok_or(Error::Usage)?;
    let (file, metadata) = read(input).map_err(|error| Error::Read(input.into(), error))?;
    check_target(target, &metadata, options.force)?;
    let file = file.ok_or(Error::Wav("it is larger than 256 MiB"))?;
    let wav = Wav::new(&file)?;
    let old_rate = f64::from(wav.rate());
    let mut part = cut(&wav, &options)?;
    fade(&mut part, options.fade * old_rate);

    let seconds = count(part.len()) / old_rate;
    let samples = length(seconds * options.rate, options.pad);
    let rate = count(samples) / seconds;
    if !options.pad && (rate / options.rate - 1.0).abs() > LARGEST_CHANGE {
        return Err(Error::Rate(rate));
    }
    let mut resampled = resample(&part, samples, options.treble);
    let gain = normalize(&mut resampled)?;
    let data = encode(&resampled, options.format, options.shaping);

    write(target, &data, options.force)?;
    let bytes = data.len();
    let gain = 20.0 * gain.log10();
    writeln!(
        output,
        "samples = {samples}\nrate = {rate:.3} Hz\nbytes = {bytes}\ngain = {gain:.2} dB"
    )
    .map_err(Error::Print)
}

fn parse(arguments: &[OsString]) -> Option<(Options, [&Path; 2])> {
    let mut options = Options {
        format: Format::ThreeBit,
        rate: 22_050.0,
        start: 0.0,
        end: None,
        fade: 0.03,
        shaping: 0.0,
        treble: Treble::Plain,
        pad: false,
        force: false,
    };
    let mut paths = Vec::new();
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        let mut number = |low: f64, high: f64| {
            let number: f64 = arguments.next()?.to_str()?.parse().ok()?;
            (low..=high).contains(&number).then_some(number)
        };
        match argument.to_str() {
            Some("--bits") => {
                options.format = match arguments.next()?.to_str()? {
                    "3" => Format::ThreeBit,
                    "4" => Format::FourBit,
                    _ => return None,
                }
            }
            Some("--rate") => options.rate = number(8_000.0, 48_000.0)?,
            Some("--start") => options.start = number(0.0, 1e6)?,
            Some("--end") => options.end = Some(number(0.0, 1e6)?),
            Some("--fade") => options.fade = number(0.0, 0.5)?,
            Some("--shaping") => options.shaping = number(0.0, 0.9)?,
            Some("--pad") => options.pad = true,
            Some("--force") => options.force = true,
            Some("--boost") => options.treble = Treble::Boosted,
            Some(name) if name.starts_with('-') => return None,
            _ => paths.push(Path::new(argument)),
        }
    }
    Some((options, paths.try_into().ok()?))
}

/// Returns the content of a file, if it is not too large, and the facts that identify it.
fn read(path: &Path) -> io::Result<(Option<Vec<u8>>, Metadata)> {
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    let mut content = Vec::new();
    let mut source = file.take(LARGEST_FILE + 1);
    source.read_to_end(&mut content)?;
    Ok(((source.limit() > 0).then_some(content), metadata))
}

/// Refuses a target whose content or whose publication would be a loss.
fn check_target(target: &Path, input: &Metadata, force: bool) -> Result<(), Error> {
    let is_input = |target: Metadata| (target.dev(), target.ino()) == (input.dev(), input.ino());
    if fs::metadata(target).is_ok_and(is_input) {
        return Err(Error::SameFile(target.into()));
    }
    if !force && fs::symlink_metadata(target).is_ok() {
        return Err(Error::Exists(target.into()));
    }
    if is_tracked(target) {
        return Err(Error::Tracked(target.into()));
    }
    Ok(())
}

/// Returns whether `target` lies in a git repository that does not ignore it.
///
/// Without git, or outside a repository, nothing can be committed by mistake.
fn is_tracked(target: &Path) -> bool {
    const NOT_IGNORED: i32 = 1;
    let target = fs::canonicalize(target).unwrap_or_else(|_| target.into());
    let (Some(directory), Some(name)) = (target.parent(), target.file_name()) else {
        return false;
    };
    let mut git = Command::new("git");
    if !directory.as_os_str().is_empty() {
        git.current_dir(directory);
    }
    git.args(["check-ignore", "--quiet", "--"])
        .arg(name)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.code() == Some(NOT_IGNORED))
}

fn write(target: &Path, data: &[u8], force: bool) -> Result<(), Error> {
    let mut options = OpenOptions::new();
    options.write(true);
    if force {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    let result = options
        .open(target)
        .and_then(|mut file| file.write_all(data));
    result.map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => Error::Exists(target.into()),
        _ => Error::Write(target.into(), error),
    })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "both times are between 0 and a million seconds"
)]
fn cut(wav: &Wav<'_>, options: &Options) -> Result<Vec<f64>, Error> {
    let rate = f64::from(wav.rate());
    let place = |time: f64| (time * rate).round() as usize;
    let end = options.end.map_or(wav.length(), place);
    let part = place(options.start)..end;
    if !(SHORTEST_PART * rate..=LONGEST_PART * rate).contains(&count(part.len())) {
        return Err(Error::Part);
    }
    wav.part(part).ok_or(Error::Part)
}

/// Lowers the last `length` samples to 0 along a squared sine.
fn fade(samples: &mut [f64], length: f64) {
    for (place, sample) in samples.iter_mut().rev().enumerate() {
        let way = (count(place) + 0.5) / length;
        if way >= 1.0 {
            break;
        }
        *sample *= (way * FRAC_PI_2).sin().powi(2);
    }
}

/// Returns the length nearest to `samples`, in whole blocks unless the last one is padded.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a part lasts at most 60 s at 48 kHz"
)]
fn length(samples: f64, pad: bool) -> usize {
    let unit = if pad { 1 } else { BLOCK_SAMPLES };
    ((samples / count(unit)).round() as usize).max(1) * unit
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a file of 256 MiB has fewer than 2 to the power of 28 samples"
)]
const fn count(samples: usize) -> f64 {
    samples as f64
}

/// Sets the loudest sample to [`PEAK`] and returns the gain.
fn normalize(samples: &mut [f64]) -> Result<f64, Error> {
    let peak = samples
        .iter()
        .fold(0.0_f64, |peak, sample| peak.max(sample.abs()));
    if peak < SILENCE {
        return Err(Error::Silence);
    }
    let gain = PEAK / peak;
    for sample in samples {
        *sample *= gain;
    }
    Ok(gain)
}
