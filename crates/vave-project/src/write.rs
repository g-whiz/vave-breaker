use vave_engine::chops::Chops;
use vave_mod::{
    ConnectionIndex, Curve, Descriptor, LaneIndex, ModulatorKind, ModuleDescriptor, Norm,
    ParameterIndex, Patch, Place,
};
use vave_seq::{
    CLIP_NOTES, CLIP_STEPS, ClipId, ClipIndex, ClipStep, ClipSwing, ClipView, LaneView, Launch,
    Note, PhantomStep, SceneIndex, Song, StepLength, TrackIndex, Tuning, UserTuningIndex,
};

use crate::{
    Project, SharedModule,
    code::{self, Section},
    crc::Crc,
    value::{self, NO_VALUE},
};

/// Takes the bytes of a body in their order.
trait Sink {
    fn put(&mut self, bytes: &[u8]);
}

/// The number of bytes.
struct Length(usize);

impl Sink for Length {
    fn put(&mut self, bytes: &[u8]) {
        self.0 += bytes.len();
    }
}

struct Summary {
    length: usize,
    crc: Crc,
}

impl Sink for Summary {
    fn put(&mut self, bytes: &[u8]) {
        self.length += bytes.len();
        self.crc.add(bytes);
    }
}

/// The bytes of a part of the body.
struct Window<'a> {
    /// The number of bytes before the part.
    before: usize,
    rest: &'a mut [u8],
}

impl Sink for Window<'_> {
    fn put(&mut self, bytes: &[u8]) {
        let skipped = self.before.min(bytes.len());
        self.before -= skipped;
        let bytes = bytes.get(skipped..).unwrap_or_default();
        let rest = core::mem::take(&mut self.rest);
        let (part, rest) = rest.split_at_mut(rest.len().min(bytes.len()));
        for (entry, byte) in part.iter_mut().zip(bytes) {
            *entry = *byte;
        }
        self.rest = rest;
    }
}

/// The rest of a stored body, as long as it equals the bytes so far.
struct Comparison<'a>(Option<&'a [u8]>);

impl Sink for Comparison<'_> {
    fn put(&mut self, bytes: &[u8]) {
        self.0 = self.0.and_then(|rest| rest.strip_prefix(bytes));
    }
}

/// Returns whether `body` is the body of a project.
pub(crate) fn is_body(project: &Project, body: &[u8]) -> bool {
    let mut comparison = Comparison(Some(body));
    write(project, &mut comparison);
    comparison.0.is_some_and(<[u8]>::is_empty)
}

/// Returns the length and the CRC of the body of a project.
pub(crate) fn measure(project: &Project) -> (usize, u32) {
    let mut summary = Summary {
        length: 0,
        crc: Crc::START,
    };
    write(project, &mut summary);
    (summary.length, summary.crc.value())
}

/// Writes the part of the body that starts at `before` to `part`, and nothing
/// after the end of the body.
pub(crate) fn write_part(project: &Project, before: usize, part: &mut [u8]) {
    write(project, &mut Window { before, rest: part });
}

fn write(project: &Project, sink: &mut dyn Sink) {
    let song = project.song();
    section(sink, Section::Settings, &|sink| settings(sink, project));
    section(sink, Section::Shared, &|sink| {
        for (place, module) in (0..).zip(project.shared()) {
            shared_module(sink, place, module);
        }
    });
    section(sink, Section::Tunings, &|sink| tunings(sink, song));
    section(sink, Section::Scenes, &|sink| scenes(sink, song));
    let tracks = project.patches().iter().zip(project.chops());
    for (track, (patch, chops)) in TrackIndex::all().zip(tracks) {
        section(sink, Section::Modules(track), &|sink| modules(sink, patch));
        section(sink, Section::Slots(track), &|sink| slots(sink, patch));
        section(sink, Section::Connections(track), &|sink| {
            connections(sink, patch);
        });
        section(sink, Section::Clips(track), &|sink| {
            for index in ClipIndex::all() {
                clip(sink, patch, index, song.clip(ClipId::new(track, index)));
            }
        });
        section(sink, Section::Chops(track), &|sink| {
            self::chops(sink, chops);
        });
    }
}

/// Writes a section, unless it is empty.
fn section(sink: &mut dyn Sink, section: Section, content: &dyn Fn(&mut dyn Sink)) {
    let mut length = Length(0);
    content(&mut length);
    if length.0 == 0 {
        return;
    }
    let [low, high] = u16::try_from(length.0).unwrap_or(u16::MAX).to_le_bytes();
    sink.put(&[section.code(), 0, low, high]);
    content(sink);
}

fn settings(sink: &mut dyn Sink, project: &Project) {
    let settings = project.settings();
    sink.put(&settings.tempo().hundredths().to_le_bytes());
    sink.put(&[
        code::swing_grid_code(settings.swing_grid()),
        settings.swing_share(),
        settings.key().semitones(),
        code::mode_code(settings.mode()),
        code::quantization_code(settings.quantization()),
    ]);
    sink.put(&project.song().seed().to_le_bytes());
    sink.put(&[code::SEED_FROZEN]);
}

fn shared_module(sink: &mut dyn Sink, place: u8, shared: &SharedModule) {
    if let Some(module) = shared.module() {
        sink.put(&[place, module.kind().number()]);
        values(sink, module, &|number| {
            Some((shared.curve(number)?, shared.value(number)?))
        });
    }
}

/// Writes a value for each number up to the highest one of the module.
fn values(
    sink: &mut dyn Sink,
    module: &ModuleDescriptor,
    value: &dyn Fn(u8) -> Option<(Curve, Norm)>,
) {
    let numbers = module.parameters().iter().map(Descriptor::number);
    let count = numbers.max().map_or(0, |number| number.saturating_add(1));
    sink.put(&[count]);
    for number in 0..count {
        let stored = value(number).map_or(NO_VALUE, |(curve, value)| value::stored(curve, value));
        sink.put(&stored.to_le_bytes());
    }
}

fn tunings(sink: &mut dyn Sink, song: &Song) {
    for index in UserTuningIndex::all() {
        let tuning = song.tuning(index);
        if *tuning != Tuning::EQUAL {
            sink.put(&[index.number()]);
            for offset in tuning.offsets() {
                sink.put(&offset.tenths().to_le_bytes());
            }
        }
    }
}

fn scenes(sink: &mut dyn Sink, song: &Song) {
    for index in SceneIndex::all() {
        let scene = song.scene(index);
        let mut launches = TrackIndex::all().map(|track| scene.launch(track));
        if scene.mode().is_none() && launches.all(|launch| launch == Launch::Keep) {
            continue;
        }
        sink.put(&[index.number()]);
        for track in TrackIndex::all() {
            sink.put(&[code::launch_code(scene.launch(track))]);
        }
        sink.put(&scene.mode().map_or([0; 2], |(key, mode)| {
            [key.semitones() + 1, code::mode_code(mode)]
        }));
    }
}

fn patch_values(sink: &mut dyn Sink, patch: &Patch, place: Place, module: &ModuleDescriptor) {
    values(sink, module, &|number| {
        let parameter = patch.parameter(place, number)?;
        let curve = patch.descriptor(parameter)?.curve();
        Some((curve, patch.base(parameter)))
    });
}

fn modules(sink: &mut dyn Sink, patch: &Patch) {
    for place in code::module_places() {
        if let Some(module) = patch.module(place) {
            sink.put(&[code::place_code(place), module.kind().number()]);
            patch_values(sink, patch, place, module);
        }
    }
}

fn slots(sink: &mut dyn Sink, patch: &Patch) {
    for slot in code::slots() {
        let Some(modulator) = patch.slot(slot) else {
            continue;
        };
        let module = modulator.kind().descriptor();
        let scope = code::scope_code(modulator.scope());
        sink.put(&[slot.number(), module.kind().number(), scope]);
        patch_values(sink, patch, Place::Slot(slot), module);
        if modulator.kind() == ModulatorKind::Steps {
            let steps = patch.steps(slot);
            sink.put(&[code::STEP_COUNT]);
            for amount in steps {
                sink.put(&amount.steps().to_le_bytes());
            }
        }
    }
}

fn connections(sink: &mut dyn Sink, patch: &Patch) {
    for index in ConnectionIndex::all() {
        let Some(connection) = patch.connection(index) else {
            continue;
        };
        let [place, number] = address(patch, connection.target());
        let source = code::source_code(connection.source());
        let scaling = connection.scaling().map_or(0, code::source_code);
        sink.put(&[index.number(), source, scaling, place, number]);
        sink.put(&connection.amount().steps().to_le_bytes());
    }
}

/// Returns the place and the number of a parameter. A parameter that no module
/// declares gets a place that a load refuses.
fn address(patch: &Patch, parameter: ParameterIndex) -> [u8; 2] {
    let slots = code::slots().map(Place::Slot);
    let place = code::module_places()
        .chain(slots)
        .find(|place| place.contains(parameter));
    match (place, patch.descriptor(parameter)) {
        (Some(place), Some(descriptor)) => [code::place_code(place), descriptor.number()],
        _ => [u8::MAX; 2],
    }
}

fn chops(sink: &mut dyn Sink, chops: &Chops) {
    let numbers = (0..=u8::MAX).take(Chops::COUNT);
    for (number, chop) in numbers.filter_map(|number| Some((number, chops.get(number)?))) {
        sink.put(&[number, chop.recording()]);
        for sample in [chop.start(), chop.end()] {
            let [low, middle, high, _] = sample.to_le_bytes();
            sink.put(&[low, middle, high]);
        }
    }
}

fn clip(sink: &mut dyn Sink, patch: &Patch, index: ClipIndex, clip: ClipView<'_>) {
    let settings = clip.settings();
    let (count, lanes) = (clip.notes().count(), lanes(clip).count());
    let is_new = settings.steps().number() == code::NEW_CLIP_STEPS
        && settings.step_length() == StepLength::Sixteenth
        && settings.swing() == ClipSwing::Follows;
    if is_new && count == 0 && lanes == 0 {
        return;
    }
    sink.put(&[
        index.number(),
        settings.steps().number(),
        code::step_length_code(settings.step_length()),
        code::clip_swing_code(settings.swing()),
        u8::try_from(count).unwrap_or(u8::MAX),
        u8::try_from(lanes).unwrap_or(u8::MAX),
    ]);

    let mut notes = [[0; Note::BYTES]; CLIP_NOTES];
    for (entry, note) in notes.iter_mut().zip(clip.notes()) {
        *entry = note.to_bytes();
    }
    let notes = notes.get_mut(..count).unwrap_or_default();
    sort_notes(notes);
    sink.put(notes.as_flattened());

    for (index, view) in self::lanes(clip) {
        lane(sink, patch, index, view);
    }
}

/// Sorts notes with a heap. The sort of `core` calls itself, so its need for stack
/// depends on the notes, and the stack of the device is small.
fn sort_notes(notes: &mut [[u8; Note::BYTES]]) {
    for root in (0..notes.len() / 2).rev() {
        sift_down(notes, root);
    }
    for end in (1..notes.len()).rev() {
        notes.swap(0, end);
        sift_down(notes.get_mut(..end).unwrap_or_default(), 0);
    }
}

/// Moves a note down until no note below it comes later.
fn sift_down(notes: &mut [[u8; Note::BYTES]], mut root: usize) {
    loop {
        let order = |index: usize| notes.get(index).map(code::note_order);
        let (left, right) = (2 * root + 1, 2 * root + 2);
        let child = if order(right) > order(left) {
            right
        } else {
            left
        };
        if order(child) <= order(root) {
            return;
        }
        notes.swap(root, child);
        root = child;
    }
}

fn lanes(clip: ClipView<'_>) -> impl Iterator<Item = (LaneIndex, LaneView<'_>)> {
    LaneIndex::all().filter_map(move |index| Some((index, clip.lane(index)?)))
}

fn lane(sink: &mut dyn Sink, patch: &Patch, index: LaneIndex, lane: LaneView<'_>) {
    let settings = lane.settings();
    let [place, number] = address(patch, settings.parameter());
    let stored = |value| {
        let descriptor = patch.descriptor(settings.parameter());
        descriptor.map_or(NO_VALUE, |entry| value::stored(entry.curve(), value))
    };
    let (phantom_step, own_value) = match settings.phantom_step() {
        PhantomStep::Wrap => (code::PHANTOM_WRAP, 0),
        PhantomStep::Hold => (code::PHANTOM_HOLD, 0),
        PhantomStep::Value(value) => (code::PHANTOM_VALUE, stored(value)),
    };
    let interpolation = code::interpolation_code(settings.interpolation());
    sink.put(&[index.number(), place, number, interpolation, phantom_step]);
    sink.put(&own_value.to_le_bytes());

    let mut steps = [0; CLIP_STEPS / 8];
    let values = || ClipStep::all().filter_map(|step| Some((step, lane.value(step)?)));
    for (step, _) in values() {
        if let Some(bits) = steps.get_mut(usize::from(step.number() / 8)) {
            *bits |= 1 << (step.number() % 8);
        }
    }
    sink.put(&steps);
    for (_, value) in values() {
        sink.put(&stored(value).to_le_bytes());
    }
}
