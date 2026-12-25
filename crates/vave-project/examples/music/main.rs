//! Plays a song with the sequencer and the sound engine into a WAV file in the directory that
//! is the only argument, and prints what it measured.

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

use vave_dsp::{SAMPLE_RATE, limiter::Limiter};
use vave_engine::MIXER;
use vave_mod::Norm;
use vave_seq::TrackIndex;

use player::{Recording, play};

/// The parameter of the mixer that sets the level ahead of the limiter.
const MASTER_LEVEL: (u8, &str) = (6, "Master level");

/// The parameter of the mixer that mutes the first track.
const FIRST_MUTE: u8 = 8;

/// How much quieter the second pass is, so that its peaks stay below the ceiling.
const HEADROOM: f32 = -18.0;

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
fn mean(sound: &[[f32; 2]]) -> f32 {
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
    let gain = sound::gain(-HEADROOM);
    let frames = loud.sound.len().max(1) as f32;
    let reductions = loud.sound.iter().zip(&quiet.sound).map(|(loud, quiet)| {
        let [before, after] = [quiet, loud].map(|frame| frame[0].abs().max(frame[1].abs()));
        if before * gain > 0.05 {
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
        ("mean level", mean(&loud.sound)),
        ("peak ahead of the limiter", gain * peak(&quiet.sound)),
        ("ceiling of the limiter", Limiter::CEILING),
    ] {
        writeln!(output, "{name}: {:.1} dBFS", decibels(level))?;
    }
    writeln!(output, "largest reduction by the limiter: {largest:.1} dB")?;
    writeln!(output, "time with a reduction above 0.1 dB: {share:.2}%")?;
    for (number, peak) in (1..).zip(loud.peaks) {
        writeln!(output, "peak of track {number}: {:.1} dBFS", decibels(peak))?;
    }
    writeln!(output, "faults: {}", loud.faults)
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

    let level = sound::value(
        &MIXER,
        MASTER_LEVEL.1,
        sound::gain(song::MASTER_LEVEL + HEADROOM),
    )?;
    project.shared_mut()[0].set(MASTER_LEVEL.0, level)?;
    let quiet = play(&project, &script, song::QUARTERS)?;
    let mut output = io::stdout().lock();
    print_measurements(&mut output, &song, &quiet)?;

    for (track, number) in TrackIndex::all().zip(1..) {
        let mut project = song::project()?;
        for other in TrackIndex::all().filter(|other| *other != track) {
            project.shared_mut()[0].set(FIRST_MUTE + other.number(), Norm::ONE)?;
        }
        let solo = play(&project, &script, song::QUARTERS)?;
        let level = decibels(mean(&solo.sound));
        writeln!(
            output,
            "mean level of track {number} alone: {level:.1} dBFS"
        )?;
        wav::write(&directory.join(format!("track-{number}.wav")), &solo.sound)?;
    }
    Ok(())
}
