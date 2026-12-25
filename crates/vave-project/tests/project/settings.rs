use vave_mod::{Patch, PatchChange, Place};
use vave_project::Settings;
use vave_seq::{
    Key, LaunchQuantization, MELODIC_EFFECTS, Mode, Sequencer, Status, TRACKS, Tempo, TrackIndex,
};

/// Returns the status with the patches of melodic tracks, which follow the key and the mode of
/// the sequencer.
fn status(sequencer: &Sequencer) -> Status {
    let mut patch = Patch::new();
    let effects = PatchChange::Module(Place::NoteEffects, Some(&MELODIC_EFFECTS));
    patch.apply(&effects).unwrap();
    let patches: Box<[Patch; TRACKS]> = vec![patch; TRACKS].try_into().unwrap();
    sequencer.status(&patches)
}

fn assert_in_force(settings: Settings, status: &Status) {
    assert_eq!(status.tempo(), settings.tempo());
    assert_eq!(status.quantization(), settings.quantization());
    for track in TrackIndex::all() {
        let track = status.track(track);
        assert_eq!(
            (track.key(), track.mode()),
            (settings.key(), settings.mode())
        );
    }
}

#[test]
fn an_empty_project_has_the_settings_of_a_new_sequencer() {
    let sequencer = Sequencer::new();
    assert_in_force(Settings::new(), &status(&sequencer));
}

#[test]
fn the_commands_bring_every_setting_into_force() {
    let settings = Settings::new()
        .with_tempo(Tempo::new(9_050).unwrap())
        .with_mode(Key::new(9).unwrap(), Mode::Blues)
        .with_quantization(LaunchQuantization::Quarter);
    let mut sequencer = Sequencer::new();
    for command in settings.commands() {
        sequencer.command(command);
    }
    assert_in_force(settings, &status(&sequencer));
}
