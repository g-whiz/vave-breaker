use core::error::Error;

use vave_dsp::{
    SAMPLE_RATE,
    drums::metal::{LOOP_SAMPLES, Loops},
    reverb::Reverb,
};
use vave_engine::{
    Engine, Fault, StereoBlock, Track, TrackInput, check_instruments,
    mixer::{DELAY_SAMPLES, Lines, MixerChange, Performance},
};
use vave_mod::{ModuleDescriptor, Place};
use vave_project::Project;
use vave_seq::{BlockOutput, Command, Sequencer, TRACKS, TrackIndex};

/// The sound of a song, with what the tracks reported.
pub(crate) struct Recording {
    pub(crate) sound: Vec<[f32; 2]>,
    /// The largest sample of each track ahead of the mixer.
    pub(crate) peaks: [f32; TRACKS],
    /// Every fault of a track, and every note that the sequencer refused or stole.
    pub(crate) faults: u32,
}

/// Plays `project` and gives each command of `script` when its number of quarter notes has
/// passed. The song lasts for `quarters` quarter notes.
pub(crate) fn play(
    project: &Project,
    script: &[(u32, Command)],
    quarters: u32,
) -> Result<Recording, Box<dyn Error>> {
    let kinds = project
        .patches()
        .each_ref()
        .map(|patch| patch.module(Place::Instrument).map(ModuleDescriptor::kind));
    check_instruments(kinds)?;

    let mut oscillators = [0; LOOP_SAMPLES];
    let loops = Loops::new(&mut oscillators);
    let (mut delay, mut reverb) = (vec![0; DELAY_SAMPLES], vec![0; Reverb::LINE_SAMPLES]);
    let mut lines = Lines::new(
        delay.as_mut_slice().try_into()?,
        reverb.as_mut_slice().try_into()?,
    );
    let mut engine = Box::new(Engine::new());
    let (tracks, mixer) = engine.split();
    let shared = &project.shared()[0];
    for descriptor in vave_engine::MIXER.parameters() {
        let number = descriptor.number();
        let value = shared.value(number).unwrap_or(descriptor.default_value());
        mixer.apply(MixerChange::new(number, value))?;
    }

    let mut patches = Box::new(project.patches().clone());
    let (mut sequencer, mut events) = (Sequencer::new(), BlockOutput::new());
    let settings = project.settings();
    for command in settings.commands() {
        sequencer.command(command);
    }

    let frames_per_quarter = 6000.0 * SAMPLE_RATE / f32::from(settings.tempo().hundredths());
    let mut script = script.iter().peekable();
    let (mut output, mut sound) = (StereoBlock::SILENT, Vec::new());
    let mut peaks = [0.0_f32; TRACKS];
    loop {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a song has far fewer samples than an f32 counts exactly"
        )]
        let position = sound.len() as f32 / frames_per_quarter;
        #[expect(clippy::cast_precision_loss, reason = "a song has few quarter notes")]
        let is_due = |quarter: u32| quarter as f32 <= position;
        if is_due(quarters) {
            break;
        }
        while let Some((_, command)) = script.next_if(|(quarter, _)| is_due(*quarter)) {
            sequencer.command(*command);
        }
        sequencer.next_block(project.song(), &patches, &mut events);
        for (((index, track), patch), chops) in TrackIndex::all()
            .zip(&mut *tracks)
            .zip(&*patches)
            .zip(project.chops())
        {
            let mut input = TrackInput::new(index, &events, &[])
                .with_chops(chops)
                .with_loops(loops);
            if sound.is_empty() {
                input = input.with_patch(patch);
            }
            track.render(&input);
        }
        for (index, patch) in TrackIndex::all().zip(&mut *patches) {
            for change in events.patch_changes(index) {
                patch.apply(&change)?;
            }
        }
        for (peak, track) in peaks.iter_mut().zip(&*tracks) {
            let [left, right] = track.report().peaks();
            *peak = peak.max(left).max(right);
        }
        let audio = tracks.each_ref().map(Track::audio);
        mixer.mix(audio, &Performance::NONE, &events, &mut lines, &mut output);
        let frames = output.left().iter().zip(output.right());
        sound.extend(frames.map(|(left, right)| [*left, *right]));
    }
    let count = |track: &Track| -> u32 {
        [
            Fault::DroppedNote,
            Fault::RefusedChange,
            Fault::UnknownModule,
            Fault::SilentRecording,
            Fault::BrokenBlock,
        ]
        .map(|fault| track.report().count(fault))
        .iter()
        .sum()
    };
    let refused = TrackIndex::all()
        .map(|track| sequencer.refused_starts(track) + sequencer.stolen_notes(track));
    Ok(Recording {
        sound,
        peaks,
        faults: tracks.iter().map(count).sum::<u32>() + refused.sum::<u32>(),
    })
}

#[cfg(test)]
mod tests {
    use vave_engine::{CHANNEL, SYNTHESIZER};
    use vave_mod::{Interpolation, LaneIndex, Norm};
    use vave_seq::{
        BLOCK_FRAMES, ClipId, ClipIndex, ClipStep, Edit, LaneSettings, Launch, Note, NoteLength,
        NoteNumber, PhantomStep, Pitch,
    };

    use super::*;
    use crate::{
        song,
        sound::{Result, Sound},
    };

    const BLOCK: usize = BLOCK_FRAMES as usize;

    #[test]
    #[ignore = "plays a whole song, and a recipe of its own runs it"]
    fn every_track_of_the_song_sounds_without_a_fault() -> Result<()> {
        let project = song::project()?;
        let recording = play(&project, &song::script(&project)?, song::QUARTERS)?;
        assert_eq!(recording.faults, 0);
        for peak in recording.peaks {
            assert!((0.05..4.0).contains(&peak), "{peak}");
        }
        let samples = recording.sound.as_flattened();
        assert!(samples.iter().all(|sample| sample.abs() <= 1.0));
        let end = &samples[samples.len() - 2 * BLOCK..];
        assert!(end.iter().all(|sample| sample.abs() < 0.05));
        Ok(())
    }

    #[test]
    fn a_clip_without_a_lane_plays_after_one_whose_lane_ends_silent() -> Result<()> {
        let mut project = Project::new();
        let track = TrackIndex::new(0)?;
        let mut sound = Sound::new(&mut project, track);
        sound.module(Place::Instrument, &SYNTHESIZER, &[])?;
        sound.module(Place::Channel, &CHANNEL, &[("Level", 1.0)])?;
        let level = sound.parameter(Place::Channel, "Level")?;

        let [silent, plain] = [0, 1].map(ClipIndex::new);
        let [silent, plain] = [silent?, plain?];
        let step = ClipStep::new(0)?;
        let pitch = Pitch::Note(NoteNumber::new(57)?);
        for clip in [silent, plain] {
            let note = Note::new(step, NoteLength::new(3600)?, pitch);
            project.edit_song(&Edit::Note(ClipId::new(track, clip), note))?;
        }
        let (clip, lane) = (ClipId::new(track, silent), LaneIndex::new(0)?);
        let settings = LaneSettings::new(level, Interpolation::Hold, PhantomStep::Wrap);
        project.edit_song(&Edit::Lane(clip, lane, Some(settings)))?;
        project.edit_song(&Edit::Value(clip, lane, step, Some(Norm::ZERO)))?;

        let script = [
            (0, Command::Launch(track, Launch::Start(silent))),
            (0, Command::Start),
            (2, Command::Launch(track, Launch::Start(plain))),
        ];
        let recording = play(&project, &script, 8)?;
        let (first, second) = recording.sound.split_at(recording.sound.len() / 2);
        let loudest = |sound: &[[f32; 2]]| {
            let samples = sound.iter().flatten();
            samples.fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
        };
        assert!(loudest(&first[..first.len() - BLOCK]) < 0.001);
        assert!(loudest(second) > 0.05);
        assert_eq!(recording.faults, 0);
        Ok(())
    }
}
