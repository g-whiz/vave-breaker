use vave_mod::{
    ConnectionIndex, Curve, Descriptor, InsertIndex, LaneIndex, Norm, Patch, Place, SlotIndex,
};
use vave_project::Project;
use vave_seq::{
    ClipId, ClipIndex, ClipStep, ClipView, PhantomStep, SceneIndex, TrackIndex, UserTuningIndex,
};

/// Reduces a value to what a project stores of it.
fn kept(descriptor: &Descriptor, value: Norm) -> u16 {
    match descriptor.curve() {
        Curve::Choices(names) => value.choice(u8::try_from(names.len()).unwrap()).into(),
        _ => value.steps(),
    }
}

pub(crate) fn places() -> Vec<Place> {
    let mut places = vec![Place::Instrument, Place::NoteEffects, Place::Channel];
    places.extend(InsertIndex::all().map(Place::Insert));
    places.extend(SlotIndex::all().map(Place::Slot));
    places
}

/// Checks that two projects are equal, apart from the order of the notes and the
/// exact value of choices.
pub(crate) fn assert_same(first: &Project, second: &Project) {
    assert_eq!(first.name(), second.name());
    assert_eq!(first.settings(), second.settings());
    for (first, second) in first.shared().iter().zip(second.shared()) {
        assert_eq!(first.module(), second.module());
        for descriptor in first.module().map_or(&[][..], |module| module.parameters()) {
            let [first, second] = [first, second].map(|module| {
                let value = module.value(descriptor.number()).unwrap();
                kept(descriptor, value)
            });
            assert_eq!(first, second);
        }
    }
    let (first_song, second_song) = (first.song(), second.song());
    assert_eq!(first_song.seed(), second_song.seed());
    assert_eq!(
        first_song.free_note_chunks(),
        second_song.free_note_chunks()
    );
    assert_eq!(first_song.free_lane_pages(), second_song.free_lane_pages());
    for index in UserTuningIndex::all() {
        assert_eq!(first_song.tuning(index), second_song.tuning(index));
    }
    for index in SceneIndex::all() {
        assert_eq!(first_song.scene(index), second_song.scene(index));
    }
    for (track, patches) in TrackIndex::all().zip(first.patches().iter().zip(second.patches())) {
        assert_same_patch(patches.0, patches.1);
        let position = usize::from(track.number());
        assert_eq!(first.chops()[position], second.chops()[position]);
        for index in ClipIndex::all() {
            let id = ClipId::new(track, index);
            assert_same_clip(patches.0, first_song.clip(id), second_song.clip(id));
        }
    }
}

fn assert_same_patch(first: &Patch, second: &Patch) {
    for slot in SlotIndex::all() {
        assert_eq!(first.slot(slot), second.slot(slot));
        assert_eq!(first.steps(slot), second.steps(slot));
    }
    for place in places() {
        assert_eq!(first.module(place), second.module(place));
        for descriptor in first
            .module(place)
            .map_or(&[][..], |module| module.parameters())
        {
            let parameter = first.parameter(place, descriptor.number()).unwrap();
            assert_eq!(
                kept(descriptor, first.base(parameter)),
                kept(descriptor, second.base(parameter))
            );
        }
    }
    for index in ConnectionIndex::all() {
        assert_eq!(first.connection(index), second.connection(index));
    }
}

fn assert_same_clip(patch: &Patch, first: ClipView<'_>, second: ClipView<'_>) {
    assert_eq!(first.settings(), second.settings());
    let [first_notes, second_notes] = [first, second].map(|clip| {
        let mut notes: Vec<_> = clip.notes().map(vave_seq::Note::to_bytes).collect();
        notes.sort_unstable();
        notes
    });
    assert_eq!(first_notes, second_notes);
    for index in LaneIndex::all() {
        let (first, second) = (first.lane(index), second.lane(index));
        assert_eq!(first.is_some(), second.is_some());
        let (Some(first), Some(second)) = (first, second) else {
            continue;
        };
        let parameter = first.settings().parameter();
        assert_eq!(parameter, second.settings().parameter());
        assert_eq!(
            first.settings().interpolation(),
            second.settings().interpolation()
        );
        let descriptor = patch.descriptor(parameter).unwrap();
        let [first_step, second_step] =
            [first, second].map(|lane| match lane.settings().phantom_step() {
                PhantomStep::Wrap => (0, 0),
                PhantomStep::Hold => (1, 0),
                PhantomStep::Value(value) => (2, kept(descriptor, value)),
            });
        assert_eq!(first_step, second_step);
        for step in ClipStep::all() {
            let value = |value: Option<Norm>| value.map(|value| kept(descriptor, value));
            assert_eq!(value(first.value(step)), value(second.value(step)));
        }
    }
}
