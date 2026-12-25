//! Plays a song with the sequencer and the sound engine, and prints what it measured.
//!
//! The only argument is a directory. The example writes `song.wav` there, `track-1.wav` to
//! `track-4.wav` with one track each, and `song.md`, a table of what enters when.

mod player;
mod song;
mod sound;
mod wav;

use core::error::Error;
use std::{
    env, fs,
    io::{self, Write as _},
    path::PathBuf,
};

use vave_dsp::{SAMPLE_RATE, decibels_to_gain, limiter::Limiter};
use vave_engine::MIXER;
use vave_project::Project;
use vave_seq::TrackIndex;

use player::{Recording, play};

/// How much quieter the second pass is, so that its peaks stay below the ceiling.
const HEADROOM: f32 = -18.0;

/// The level ahead of the limiter above which its reduction counts, about -26 dBFS. A quieter
/// frame has too few digits for a ratio, and the limiter does not start to work there.
const LOUD_ENOUGH: f32 = 0.05;

fn decibels(gain: f32) -> f32 {
    20.0 * gain.max(1e-9).log10()
}

fn peak(sound: &[[f32; 2]]) -> f32 {
    let samples = sound.iter().flatten();
    samples.fold(0.0, |peak, sample| peak.max(sample.abs()))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a song has far fewer samples than an f32 counts exactly"
)]
fn root_mean_square(sound: &[[f32; 2]]) -> f32 {
    let squares: f64 = sound
        .iter()
        .flatten()
        .map(|sample| f64::from(*sample).powi(2))
        .sum();
    #[expect(clippy::cast_possible_truncation, reason = "a level needs few digits")]
    let squares = squares as f32;
    (squares / (2 * sound.len().max(1)) as f32).sqrt()
}

/// Prints how loud the song is and how hard the limiter works.
///
/// `quiet` is the same song below the ceiling, so it shows the mix without the limiter.
#[expect(
    clippy::cast_precision_loss,
    reason = "a song has far fewer samples than an f32 counts exactly"
)]
fn print_measurements(
    output: &mut impl io::Write,
    loud: &Recording,
    quiet: &Recording,
) -> io::Result<()> {
    let gain = decibels_to_gain(-HEADROOM);
    let frames = loud.sound.len().max(1) as f32;
    let reductions = loud.sound.iter().zip(&quiet.sound).map(|(loud, quiet)| {
        let [before, after] = [quiet, loud].map(|frame| frame[0].abs().max(frame[1].abs()));
        if before * gain > LOUD_ENOUGH {
            decibels(after / (before * gain))
        } else {
            0.0
        }
    });
    let reductions: Vec<f32> = reductions.collect();
    let largest = reductions.iter().copied().fold(0.0, f32::min);
    let active = reductions.iter().filter(|reduction| **reduction < -0.1);
    let share = 100.0 * active.count() as f32 / frames;

    writeln!(output, "length: {:.1} s", frames / SAMPLE_RATE)?;
    for (name, level) in [
        ("peak", peak(&loud.sound)),
        ("RMS level", root_mean_square(&loud.sound)),
        ("peak ahead of the limiter", gain * peak(&quiet.sound)),
        ("ceiling of the limiter", Limiter::CEILING),
    ] {
        writeln!(output, "{name}: {:.1} dBFS", decibels(level))?;
    }
    writeln!(
        output,
        "largest reduction by the limiter, above {:.0} dBFS: {largest:.1} dB",
        decibels(LOUD_ENOUGH)
    )?;
    writeln!(output, "time with a reduction above 0.1 dB: {share:.2}%")?;
    for (number, peak) in (1..).zip(loud.peaks) {
        writeln!(output, "peak of track {number}: {:.1} dBFS", decibels(peak))?;
    }
    writeln!(output, "faults: {}", loud.faults)
}

/// Sets a parameter of the mixer to a value in its unit.
fn set_mixer(project: &mut Project, name: &str, target: f32) -> sound::Result<()> {
    let (number, value) = sound::value(&MIXER, name, target)?;
    Ok(project.shared_mut()[0].set(number, value)?)
}

fn main() -> Result<(), Box<dyn Error>> {
    let directory = env::args_os().nth(1).ok_or("the argument is a directory")?;
    let directory = PathBuf::from(directory);
    fs::create_dir_all(&directory)?;
    let mut project = song::project()?;
    let script = song::script(&project)?;
    let song = play(&project, &script, song::QUARTERS)?;
    wav::write(&directory.join("song.wav"), &song.sound)?;
    fs::write(directory.join("song.md"), song::table())?;

    let level = decibels_to_gain(song::MASTER_LEVEL + HEADROOM);
    set_mixer(&mut project, "Master level", level)?;
    let quiet = play(&project, &script, song::QUARTERS)?;
    let mut output = io::stdout().lock();
    print_measurements(&mut output, &song, &quiet)?;

    for (track, number) in TrackIndex::all().zip(1..) {
        let mut project = song::project()?;
        for other in TrackIndex::all().filter(|other| *other != track) {
            set_mixer(&mut project, &format!("Mute {}", other.number() + 1), 1.0)?;
        }
        let solo = play(&project, &script, song::QUARTERS)?;
        let level = decibels(root_mean_square(&solo.sound));
        writeln!(output, "RMS level of track {number} alone: {level:.1} dBFS")?;
        wav::write(&directory.join(format!("track-{number}.wav")), &solo.sound)?;
    }
    Ok(())
}
