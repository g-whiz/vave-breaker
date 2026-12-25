use vave_engine::chops::Chops;
use vave_mod::{
    ConnectionIndex, Descriptor, LANES, LaneIndex, ModulatorKind, ModuleDescriptor, Norm,
    ParameterIndex, Patch, Place,
};
use vave_seq::{
    CLIP_NOTES, CLIP_STEPS, CLIPS, ClipId, ClipIndex, ClipStep, ClipView, LaneView, Launch, Note,
    PhantomStep, SceneIndex, Song, StepLength, TrackIndex, Tuning, UserTuningIndex,
};

use crate::{
    Project, SharedModule,
    code::{self, Section},
    counts::{BODY_BYTES, CLIP_RECORD, LANE_RECORD, SECTION_HEADER, VALUE},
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

/// The bytes of a part of the body.
struct Window<'a> {
    /// The offset of the next byte in the body.
    position: usize,
    /// The number of bytes before the part.
    before: usize,
    rest: &'a mut [u8],
}

impl Sink for Window<'_> {
    fn put(&mut self, bytes: &[u8]) {
        let skipped = self.before.saturating_sub(self.position).min(bytes.len());
        self.position += bytes.len();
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

/// A piece of the body that is always encoded as a whole.
///
/// The clips can take most of a body, so each lane is a piece, and so are the notes of
/// each clip. Any other section is short and is one piece.
#[derive(Clone, Copy, Debug)]
struct Piece {
    section: Section,
    /// The number of the piece in its section.
    number: u8,
}

/// The pieces of a clip.
const CLIP_PIECES: usize = 1 + LANES;

impl Piece {
    const FIRST: Self = Self {
        section: Section::Settings,
        number: 0,
    };

    fn next(self) -> Option<Self> {
        let number = self.number + 1;
        let count = match self.section {
            Section::Clips(_) => 1 + CLIPS * CLIP_PIECES,
            _ => 1,
        };
        if usize::from(number) < count {
            return Some(Self { number, ..self });
        }
        let mut codes = self.section.code() + 1..=u8::MAX;
        let section = codes.find_map(Section::from_code)?;
        Some(Self { section, number: 0 })
    }

    fn write(self, project: &Project, sink: &mut dyn Sink) {
        let Section::Clips(track) = self.section else {
            let length = section_length(project, self.section);
            if length > 0 {
                put_header(sink, self.section, length);
                content(sink, project, self.section);
            }
            return;
        };
        let Some(number) = usize::from(self.number).checked_sub(1) else {
            let length = section_length(project, self.section);
            if length > 0 {
                put_header(sink, self.section, length);
            }
            return;
        };
        let Some(index) = ClipIndex::all().nth(number / CLIP_PIECES) else {
            return;
        };
        let clip = project.song().clip(ClipId::new(track, index));
        let Some(lane) = (number % CLIP_PIECES).checked_sub(1) else {
            clip_and_notes(sink, index, clip);
            return;
        };
        let lane = LaneIndex::all().nth(lane);
        let lane = lane.and_then(|index| Some((index, clip.lane(index)?)));
        let patch = project.patches().get(usize::from(track.number()));
        if let (Some((index, view)), Some(patch)) = (lane, patch) {
            self::lane(sink, patch, index, view);
        }
    }
}

/// A piece, and the offset in the body at which it starts.
#[derive(Clone, Copy, Debug)]
struct Mark {
    /// `None` after the end of the body.
    piece: Option<Piece>,
    start: usize,
}

/// Finds the pieces of the part that is wanted next without the pieces before them.
///
/// It fits only the project with which it was used first, as long as that project does
/// not change.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cursor {
    /// The piece with the first byte of the last part.
    first: Mark,
    /// The piece with the byte after the last part.
    last: Mark,
}

impl Cursor {
    pub(crate) const START: Self = Self {
        first: Mark::START,
        last: Mark::START,
    };
}

impl Mark {
    const START: Self = Self {
        piece: Some(Piece::FIRST),
        start: 0,
    };
}

/// Writes the part of the body that starts at `before` to `part`, and nothing
/// after the end of the body.
pub(crate) fn write_part(project: &Project, cursor: &mut Cursor, before: usize, part: &mut [u8]) {
    let _encoded = encode_part(project, cursor, before, part);
}

/// Does the work of [`write_part`], and returns how many bytes it had to encode for
/// that.
fn encode_part(project: &Project, cursor: &mut Cursor, before: usize, part: &mut [u8]) -> usize {
    let marks = [cursor.last, cursor.first, Mark::START];
    let mark = marks.into_iter().find(|mark| mark.start <= before);
    let mut mark = mark.unwrap_or(Mark::START);
    let end = before + part.len();
    let first = mark.start;
    let mut window = Window {
        position: mark.start,
        before,
        rest: part,
    };
    cursor.first = mark;
    while let Some(piece) = mark.piece {
        piece.write(project, &mut window);
        if window.position > end {
            break;
        }
        mark = Mark {
            piece: piece.next(),
            start: window.position,
        };
        if window.position <= before {
            cursor.first = mark;
        }
        if window.position == end {
            break;
        }
    }
    let encoded = window.position - first;
    cursor.last = mark;
    encoded
}

/// Returns whether `body` is the body of a project.
pub(crate) fn is_body(project: &Project, body: &[u8]) -> bool {
    let mut comparison = Comparison(Some(body));
    let mut next = Some(Piece::FIRST);
    while let (Some(piece), Some(_)) = (next, comparison.0) {
        piece.write(project, &mut comparison);
        next = piece.next();
    }
    comparison.0.is_some_and(<[u8]>::is_empty)
}

/// Returns the length of the body of a project, or `None` if a flash place is too small for
/// it.
pub(crate) fn stored_length(project: &Project) -> Option<u16> {
    let length = u16::try_from(length(project)).ok()?;
    (usize::from(length) <= BODY_BYTES).then_some(length)
}

fn length(project: &Project) -> usize {
    let sections = (0..=u8::MAX).filter_map(Section::from_code);
    let lengths = sections.map(|section| section_length(project, section));
    let stored = lengths.filter(|length| *length > 0);
    stored.map(|length| SECTION_HEADER + length).sum()
}

/// Returns the length of the content of a section.
fn section_length(project: &Project, section: Section) -> usize {
    if let Section::Clips(track) = section {
        let clips = ClipIndex::all().map(|index| project.song().clip(ClipId::new(track, index)));
        return clips.map(clip_length).sum();
    }
    let mut length = Length(0);
    content(&mut length, project, section);
    length.0
}

fn put_header(sink: &mut dyn Sink, section: Section, length: usize) {
    let [low, high] = u16::try_from(length).unwrap_or(u16::MAX).to_le_bytes();
    sink.put(&[section.code(), 0, low, high]);
}

/// Writes a section other than the clips, without its header.
fn content(sink: &mut dyn Sink, project: &Project, section: Section) {
    let song = project.song();
    let patch = |track: TrackIndex| project.patches().get(usize::from(track.number()));
    match section {
        Section::Settings => settings(sink, project),
        Section::Shared => {
            for (place, module) in (0..).zip(project.shared()) {
                shared_module(sink, place, module);
            }
        }
        Section::Tunings => tunings(sink, song),
        Section::Scenes => scenes(sink, song),
        Section::Modules(track) => {
            if let Some(patch) = patch(track) {
                modules(sink, patch);
            }
        }
        Section::Slots(track) => {
            if let Some(patch) = patch(track) {
                slots(sink, patch);
            }
        }
        Section::Connections(track) => {
            if let Some(patch) = patch(track) {
                connections(sink, patch);
            }
        }
        Section::Clips(_) => {}
        Section::Chops(track) => {
            if let Some(chops) = project.chops().get(usize::from(track.number())) {
                self::chops(sink, chops);
            }
        }
    }
}

fn settings(sink: &mut dyn Sink, project: &Project) {
    let settings = project.settings();
    sink.put(&settings.tempo().hundredths().to_le_bytes());
    sink.put(&[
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
            Some((shared.descriptor(number)?, shared.value(number)?))
        });
    }
}

/// Writes a value for each number up to the highest one of the module.
///
/// A parameter that joined the module later and has its default is written like one that
/// the module does not have, so an older firmware that does not know it accepts the
/// project.
fn values(
    sink: &mut dyn Sink,
    module: &ModuleDescriptor,
    value: &dyn Fn(u8) -> Option<(&'static Descriptor, Norm)>,
) {
    let numbers = module.parameters().iter().map(Descriptor::number);
    let count = numbers.max().map_or(0, |number| number.saturating_add(1));
    sink.put(&[count]);
    for number in 0..count {
        let stored = value(number).map_or(NO_VALUE, |(descriptor, value)| {
            let stored = |value| value::stored(descriptor.curve(), value);
            let is_default = stored(value) == stored(descriptor.default_value());
            if descriptor.is_later() && is_default {
                NO_VALUE
            } else {
                stored(value)
            }
        });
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
        Some((patch.descriptor(parameter)?, patch.base(parameter)))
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
    patch
        .descriptor(parameter)
        .map_or([u8::MAX; 2], |descriptor| {
            [code::place_code(Place::of(parameter)), descriptor.number()]
        })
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

/// Returns whether a clip differs from a new one, so that it needs a record.
fn is_stored(clip: ClipView<'_>) -> bool {
    let settings = clip.settings();
    settings.steps().number() != code::NEW_CLIP_STEPS
        || settings.step_length() != StepLength::Sixteenth
        || clip.notes().next().is_some()
        || lanes(clip).next().is_some()
}

/// Returns the length of a record of a clip, without encoding it.
fn clip_length(clip: ClipView<'_>) -> usize {
    if !is_stored(clip) {
        return 0;
    }
    let lanes = lanes(clip).map(|lane| LANE_RECORD + VALUE * lane_values(lane).count());
    CLIP_RECORD + Note::BYTES * clip.notes().count() + lanes.sum::<usize>()
}

/// Writes the record of a clip up to its last note.
fn clip_and_notes(sink: &mut dyn Sink, index: ClipIndex, clip: ClipView<'_>) {
    if !is_stored(clip) {
        return;
    }
    let settings = clip.settings();
    let (count, lanes) = (clip.notes().count(), lanes(clip).count());
    sink.put(&[
        index.number(),
        settings.steps().number(),
        code::step_length_code(settings.step_length()),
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

fn lanes(clip: ClipView<'_>) -> impl Iterator<Item = LaneView<'_>> {
    LaneIndex::all().filter_map(move |index| clip.lane(index))
}

fn lane_values(lane: LaneView<'_>) -> impl Iterator<Item = (ClipStep, Norm)> {
    ClipStep::all().filter_map(move |step| Some((step, lane.value(step)?)))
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
    for (step, _) in lane_values(lane) {
        if let Some(bits) = steps.get_mut(usize::from(step.number() / 8)) {
            *bits |= 1 << (step.number() % 8);
        }
    }
    sink.put(&steps);
    for (_, value) in lane_values(lane) {
        sink.put(&stored(value).to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use vave_seq::{
        ClipId, ClipIndex, ClipStep, Edit, Note, NoteLength, NoteNumber, Pitch, TRACKS, TrackIndex,
    };

    use super::{CLIP_NOTES, CLIPS, Cursor, Length, Piece, encode_part, length};
    use crate::{Project, counts::PAGE_BYTES};

    /// A project with a number of notes in each of its first clips.
    fn with_notes(clips: usize, notes: usize) -> Project {
        let mut project = Project::new();
        let places = TrackIndex::all()
            .flat_map(|track| ClipIndex::all().map(move |index| ClipId::new(track, index)));
        for clip in places.step_by(CLIPS * TRACKS / clips) {
            for number in (0..).take(notes) {
                let step = ClipStep::new(number / 8).unwrap();
                let length = NoteLength::new(240).unwrap();
                let pitch = Pitch::Note(NoteNumber::new(number % 8).unwrap());
                let edit = Edit::Note(clip, Note::new(step, length, pitch));
                project.edit_song(&edit).unwrap();
            }
        }
        project
    }

    /// Returns the offsets at which the piece with the byte at `offset` starts and ends.
    fn piece_at(project: &Project, offset: usize) -> (usize, usize) {
        let mut end = Length(0);
        let mut next = Some(Piece::FIRST);
        while let Some(piece) = next {
            let start = end.0;
            piece.write(project, &mut end);
            if end.0 > offset {
                return (start, end.0);
            }
            next = piece.next();
        }
        (end.0, end.0)
    }

    /// Encodes parts of `size` bytes, each `distance` after the last one.
    fn check_parts(project: &Project, size: usize, distance: usize) {
        let mut cursor = Cursor::START;
        let mut part = [0; 512];
        let part = part.get_mut(..size).unwrap();
        for start in (0..length(project)).step_by(distance) {
            let encoded = encode_part(project, &mut cursor, start, part);
            let overlap = if distance < size { distance } else { 0 };
            let (first, _) = piece_at(project, start.saturating_sub(overlap));
            let (_, last) = piece_at(project, start + size - 1);
            assert!(encoded <= last - first, "{size} from {start}: {encoded}");
        }
    }

    #[test]
    fn a_part_takes_no_piece_before_the_last_part() {
        for (clips, notes) in [(4, CLIP_NOTES), (16, 8)] {
            let project = with_notes(clips, notes);
            for (size, distance) in [(PAGE_BYTES, PAGE_BYTES), (512, 256), (512, 47)] {
                check_parts(&project, size, distance);
            }
        }
    }
}
