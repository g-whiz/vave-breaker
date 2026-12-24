use vave_seq::{
    ClipStep, Command, Degree, Edit, Key, Launch, Mode, Note, NoteLength, Pitch, SceneIndex,
};

use crate::stage::{Stage, clip, note, track};

/// A bar at 120 BPM lasts a little less.
const BAR_BLOCKS: u32 = 690;

/// Returns a stage whose clip `place` on each track plays the third of the mode of
/// the project and a note that names the clip.
fn stage() -> Stage {
    let mut stage = Stage::new();
    let third = Pitch::Degree(Degree::new(2).unwrap());
    let third = Note::new(
        ClipStep::new(4).unwrap(),
        NoteLength::new(300).unwrap(),
        third,
    );
    for on in 0..4 {
        for place in 0..4 {
            stage.add_notes(on, place, [note(0, 300, 40 + 10 * on + place), third]);
        }
    }
    stage
}

fn scene(stage: &mut Stage, launches: [Launch; 4], mode: Option<(Key, Mode)>) -> Command {
    let index = SceneIndex::new(0).unwrap();
    for (on, launch) in (0..).zip(launches) {
        stage.edit(Edit::Launch(index, track(on), launch));
    }
    stage.edit(Edit::SceneMode(index, mode));
    Command::Scene(index, *stage.song.scene(index))
}

/// Checks that two stages play the same for some time.
fn assert_plays_equal(first: &mut Stage, second: &mut Stage) {
    for block in 0..3 * BAR_BLOCKS {
        assert_eq!(first.block(), second.block(), "block {block}");
        assert_eq!(first.status(), second.status());
    }
}

fn cancel(on: u8) -> Command {
    Command::CancelLaunch(track(on))
}

#[test]
fn a_track_plays_on_as_if_a_launch_that_is_taken_back_had_never_been() {
    for launch in [Launch::Start(clip(1)), Launch::Stop] {
        let (mut first, mut second) = (stage(), stage());
        for stage in [&mut first, &mut second] {
            stage.play(2);
            stage.blocks(100);
        }
        first.sequencer.command(Command::Launch(track(0), launch));
        first.blocks(200);
        second.blocks(200);
        first.sequencer.command(cancel(0));
        assert_eq!(first.sequencer.waiting(track(0)), Launch::Keep);
        assert_plays_equal(&mut first, &mut second);
    }
}

#[test]
fn a_launch_that_replaced_another_one_does_not_bring_it_back() {
    let mut stage = stage();
    stage.play(1);
    stage.blocks(10);
    stage.launch(0, 1);
    stage.launch(0, 2);
    stage.sequencer.command(cancel(0));
    stage.blocks(BAR_BLOCKS);
    assert_eq!(stage.sequencer.clip(track(0)), Some(clip(0)));
}

#[test]
fn taking_back_one_launch_leaves_the_other_tracks() {
    let mut stage = stage();
    stage.play(3);
    stage.blocks(10);
    (0..3).for_each(|on| stage.launch(on, 1));
    stage.sequencer.command(cancel(1));
    stage.blocks(BAR_BLOCKS);
    let clips = [0, 1, 2, 3].map(|on| stage.sequencer.clip(track(on)));
    assert_eq!(clips, [Some(clip(1)), Some(clip(0)), Some(clip(1)), None]);
}

#[test]
fn nothing_is_taken_back_once_the_launch_has_taken_effect() {
    let (mut first, mut second) = (stage(), stage());
    let scene = scene(&mut first, [Launch::Start(clip(1)); 4], None);
    for stage in [&mut first, &mut second] {
        stage.sequencer.command(scene);
        stage.sequencer.command(Command::Start);
        stage.block();
    }
    first.sequencer.command(cancel(0));
    first.sequencer.command(Command::CancelScene);
    assert_plays_equal(&mut first, &mut second);
    assert_eq!(first.sequencer.clip(track(0)), Some(clip(1)));
}

#[test]
fn a_launch_that_is_taken_back_right_after_a_start_lets_the_old_clip_start_again() {
    let (mut first, mut second) = (stage(), stage());
    for stage in [&mut first, &mut second] {
        stage.play(1);
        stage.blocks(123);
    }
    first.launch(0, 1);
    first.launch(1, 1);
    for stage in [&mut first, &mut second] {
        stage.sequencer.command(Command::Start);
    }
    first.sequencer.command(cancel(0));
    first.sequencer.command(cancel(1));
    assert_plays_equal(&mut first, &mut second);
    assert_eq!(first.sequencer.clip(track(0)), Some(clip(0)));
}

#[test]
fn a_start_plays_a_clip_from_its_first_step_that_began_later_in_the_song() {
    let mut stage = stage();
    stage.play(1);
    stage.blocks(10);
    stage.launch(0, 1);
    stage.blocks(BAR_BLOCKS + 100);
    stage.sequencer.command(Command::Start);
    let now = stage.frame;
    assert_eq!(stage.block()[0].notes(), [(now, 41)]);
}

#[test]
fn a_stop_right_after_a_start_leaves_no_launch_behind() {
    let mut stage = stage();
    stage.play(1);
    stage.blocks(10);
    stage.sequencer.command(Command::Start);
    stage.sequencer.command(Command::Stop);
    stage.blocks(2);
    assert_eq!(stage.sequencer.waiting(track(0)), Launch::Keep);
    assert_eq!(stage.sequencer.clip(track(0)), Some(clip(0)));
}

#[test]
fn a_launch_on_a_stopped_song_can_be_taken_back() {
    let (mut first, mut second) = (stage(), stage());
    let minor = Some((Key::C, Mode::NaturalMinor));
    let scene = scene(&mut first, [Launch::Start(clip(2)); 4], minor);
    for stage in [&mut first, &mut second] {
        stage.play(1);
        stage.blocks(50);
        stage.sequencer.command(Command::Stop);
        stage.blocks(50);
    }
    first.sequencer.command(scene);
    first.blocks(10);
    second.blocks(10);
    first.sequencer.command(Command::CancelScene);
    for stage in [&mut first, &mut second] {
        stage.sequencer.command(Command::Start);
    }
    assert_plays_equal(&mut first, &mut second);
}

#[test]
fn a_scene_is_taken_back_with_its_mode_and_without_the_launch_of_a_track() {
    let (mut first, mut second) = (stage(), stage());
    let minor = Some((Key::new(3).unwrap(), Mode::NaturalMinor));
    let one = Launch::Start(clip(1));
    let scene = scene(&mut first, [one, Launch::Stop, one, Launch::Keep], minor);
    for stage in [&mut first, &mut second] {
        stage.play(4);
        stage.blocks(100);
    }
    first.launch(3, 2);
    first.sequencer.command(scene);
    first.launch(2, 1);
    second.launch(3, 2);
    second.launch(2, 1);
    first.sequencer.command(Command::CancelScene);
    assert_plays_equal(&mut first, &mut second);
    assert_eq!(first.sequencer.clip(track(2)), Some(clip(1)));
}

#[test]
fn two_scenes_that_wait_on_different_tracks_are_taken_back_together() {
    let (mut first, mut second) = (stage(), stage());
    for stage in [&mut first, &mut second] {
        stage.play(4);
        stage.blocks(100);
    }
    let (one, keep) = (Launch::Start(clip(1)), Launch::Keep);
    let minor = Some((Key::C, Mode::NaturalMinor));
    for (launches, mode) in [
        ([one, one, keep, keep], minor),
        ([keep, one, one, keep], None),
    ] {
        let scene = scene(&mut first, launches, mode);
        first.sequencer.command(scene);
    }
    first.sequencer.command(Command::CancelScene);
    assert_plays_equal(&mut first, &mut second);
}

#[test]
fn taking_back_a_launch_of_a_scene_leaves_the_rest_and_the_mode() {
    let mut stage = stage();
    let minor = Some((Key::C, Mode::NaturalMinor));
    let scene = scene(&mut stage, [Launch::Start(clip(1)); 4], minor);
    stage.play(2);
    stage.blocks(10);
    stage.sequencer.command(scene);
    stage.sequencer.command(cancel(0));
    let [first, second, ..] = stage.blocks(BAR_BLOCKS + 200);
    assert_eq!(first.numbers()[..], [62, 39, 63]);
    assert_eq!(second.numbers()[..], [62, 51, 63]);
}
