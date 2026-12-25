use vave_engine::chops::{Chop, Chops};
use vave_mod::{
    Access, Amount, Connection, ConnectionIndex, Curve, Descriptor, LANES, LaneIndex, Modulator,
    ModulatorKind, ModuleKind, Norm, ParameterIndex, Patch, PatchChange, Place, StepIndex,
};
use vave_seq::{
    CLIP_NOTES, CLIP_STEPS, ClipId, ClipIndex, ClipSettings, ClipStep, Edit, Key, LANE_PAGES,
    LaneSettings, NOTE_CHUNKS, NOTES_PER_CHUNK, Note, OCTAVE, PhantomStep, Repeats, STEP_NOTES,
    STEPS_PER_PAGE, SceneIndex, StepCount, TRACKS, Tempo, TrackIndex, Tuning, TuningOffset,
    UserTuningIndex,
};

use crate::{
    Catalogue, LoadError, LoadFault, Project, Settings, SharedModule, SharedPlace,
    code::{self, Section},
    counts::{PAGE_BYTES, SECTION_HEADER},
    value::{self, NO_VALUE},
};

/// Receives the records of a project after their checks.
pub(crate) trait Target {
    fn set_settings(&mut self, settings: Settings);
    fn set_shared(&mut self, place: SharedPlace, module: SharedModule);
    /// Begins a track, whose patch is empty.
    fn start_track(&mut self, track: TrackIndex);
    /// Returns the patch of the track that began last.
    fn patch(&mut self) -> &mut Patch;
    /// Sets a chop of the track that began last.
    fn set_chop(&mut self, number: u8, chop: Chop);
    /// Applies an edit, and returns whether the song took it.
    fn edit(&mut self, edit: &Edit) -> bool;
}

/// Checks a project and keeps nothing of it but the patch of one track.
pub(crate) struct Check<'a>(pub(crate) &'a mut Patch);

impl Target for Check<'_> {
    fn set_settings(&mut self, _: Settings) {}

    fn set_shared(&mut self, _: SharedPlace, _: SharedModule) {}

    fn start_track(&mut self, _: TrackIndex) {
        const PATCH: &Patch = &Patch::new();
        self.0.clone_from(PATCH);
    }

    fn patch(&mut self) -> &mut Patch {
        self.0
    }

    fn set_chop(&mut self, _: u8, _: Chop) {}

    fn edit(&mut self, _: &Edit) -> bool {
        true
    }
}

/// Fills an empty project.
pub(crate) struct Transfer<'a> {
    project: &'a mut Project,
    track: u8,
}

impl<'a> Transfer<'a> {
    pub(crate) const fn new(project: &'a mut Project) -> Self {
        Self { project, track: 0 }
    }
}

impl Target for Transfer<'_> {
    fn set_settings(&mut self, settings: Settings) {
        *self.project.settings_mut() = settings;
    }

    fn set_shared(&mut self, place: SharedPlace, module: SharedModule) {
        self.project.set_shared(place, module);
    }

    fn start_track(&mut self, track: TrackIndex) {
        self.track = track.number();
    }

    fn patch(&mut self) -> &mut Patch {
        self.project.patch_mut(self.track)
    }

    fn set_chop(&mut self, number: u8, chop: Chop) {
        self.project.set_chop(self.track, number, chop);
    }

    fn edit(&mut self, edit: &Edit) -> bool {
        self.project.edit_song(edit).is_ok()
    }
}

/// Copies the bytes from an offset in a body, as far as the body has them. The offset never
/// lies before that of the last call.
pub(crate) type Source<'a> = dyn FnMut(usize, &mut [u8]) + 'a;

/// Reads the body of a project from flash into `target`.
pub(crate) fn read(
    body: &[u8],
    catalogue: &Catalogue,
    target: &mut dyn Target,
) -> Result<(), LoadError> {
    let mut reading = Reading::new(body.len());
    let mut source = stored(body);
    while !reading.go_on(&mut source, catalogue, target, usize::MAX)? {}
    Ok(())
}

/// Returns the source of a body that is in memory.
pub(crate) fn stored(body: &[u8]) -> impl FnMut(usize, &mut [u8]) {
    |start, part| {
        let rest = body.get(start..).unwrap_or_default();
        let length = part.len().min(rest.len());
        if let (Some(part), Some(rest)) = (part.get_mut(..length), rest.get(..length)) {
            part.copy_from_slice(rest);
        }
    }
}

/// The number of bytes that the reader fetches at once.
const WINDOW: usize = 2 * PAGE_BYTES;

/// Where the reader is in a body.
#[derive(Clone, Copy, Debug)]
struct Position {
    /// The offset after the body.
    length: usize,
    /// The offset after the section, or after the body between two sections.
    end: usize,
    /// The offset of the next byte.
    offset: u16,
    /// The offset of the field that was read last.
    field: u16,
    section: u8,
}

/// The items that the clips have taken so far.
#[derive(Clone, Copy, Debug)]
struct Used {
    /// The chunks of notes.
    chunks: usize,
    /// The pages of values of lanes.
    pages: usize,
}

/// The section with the clips of a track, between two pieces.
#[derive(Clone, Copy, Debug)]
struct Clips {
    track: TrackIndex,
    /// The number of the last clip.
    last: Option<u8>,
    /// The clip whose lanes follow.
    open: Option<OpenClip>,
}

#[derive(Clone, Copy, Debug)]
struct OpenClip {
    id: ClipId,
    /// The number of the last lane.
    last: Option<u8>,
    /// The parameters of the lanes so far.
    automated: [Option<ParameterIndex>; LANES],
    /// The number of lanes so far, and of all.
    lanes: (u8, u8),
}

/// A body that is read in several calls. Between them, the target has to stay as it is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reading {
    position: Position,
    /// The code of the last section.
    last: Option<u8>,
    track: Option<TrackIndex>,
    /// The instruments of the tracks that were read.
    instruments: [Option<ModuleKind>; TRACKS],
    used: Used,
    clips: Option<Clips>,
}

impl Reading {
    /// Begins with a body of `length` bytes.
    pub(crate) const fn new(length: usize) -> Self {
        Self {
            position: Position {
                length,
                end: length,
                offset: 0,
                field: 0,
                section: 0,
            },
            last: None,
            track: None,
            instruments: [None; TRACKS],
            used: Used {
                chunks: 0,
                pages: 0,
            },
            clips: None,
        }
    }

    pub(crate) const fn is_at_start(&self) -> bool {
        self.position.offset == 0
    }

    /// Reads at least `bytes` more bytes into `target`, and at most one piece more than
    /// that, which is a short section, a lane, or a clip with its notes. Returns whether
    /// the body has ended.
    ///
    /// Every check comes before the use of the value, and each record reaches the
    /// target only after its own checks. The number of steps is bounded by the length
    /// of the body.
    pub(crate) fn go_on(
        &mut self,
        source: &mut Source<'_>,
        catalogue: &Catalogue,
        target: &mut dyn Target,
        bytes: usize,
    ) -> Result<bool, LoadError> {
        let start = usize::from(self.position.offset);
        let mut window = [0; WINDOW];
        source(start, &mut window);
        let mut reader = Reader {
            input: Input {
                source,
                window: &mut window,
                window_start: start,
                position: self.position,
            },
            catalogue,
            target,
            state: self,
        };
        let has_ended = loop {
            if reader.state.clips.is_none() && reader.input.is_at_end() {
                break true;
            }
            if usize::from(reader.input.position.offset) - start >= bytes {
                break false;
            }
            reader.piece()?;
        };
        self.position = reader.input.position;
        if has_ended && self.last.is_none() {
            return Err(LoadError::new(LoadFault::MissingSection));
        }
        Ok(has_ended)
    }
}

/// The bytes of a body, of which only those up to the end of the section can be
/// read.
struct Input<'a> {
    source: &'a mut Source<'a>,
    /// The bytes from the offset `window_start`. They are borrowed, because each move of
    /// the reader could leave another copy of them on the stack.
    window: &'a mut [u8; WINDOW],
    window_start: usize,
    position: Position,
}

impl Input<'_> {
    fn is_at_end(&self) -> bool {
        usize::from(self.position.offset) >= self.position.end
    }

    /// Reports a fault in the field that was read last.
    const fn error(&self, fault: LoadFault) -> LoadError {
        LoadError::at(fault, self.position.section, self.position.field)
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], LoadError> {
        self.position.field = self.position.offset;
        let start = usize::from(self.position.offset);
        if self.position.end.saturating_sub(start) < N {
            return Err(self.error(LoadFault::Truncated));
        }
        let bytes = self.fetch(start);
        self.position.offset = self
            .position
            .offset
            .saturating_add(u16::try_from(N).unwrap_or(u16::MAX));
        Ok(bytes)
    }

    /// Returns the bytes from an offset, which mostly lie in the present window.
    fn fetch<const N: usize>(&mut self, start: usize) -> [u8; N] {
        let window = self.window.get(start.wrapping_sub(self.window_start)..);
        if let Some(bytes) = window.and_then(<[u8]>::first_chunk) {
            return *bytes;
        }
        self.window_start = start;
        (self.source)(start, self.window);
        self.window.first_chunk().copied().unwrap_or([0; N])
    }

    fn byte(&mut self) -> Result<u8, LoadError> {
        let [byte] = self.take()?;
        Ok(byte)
    }

    fn half_word(&mut self) -> Result<u16, LoadError> {
        Ok(u16::from_le_bytes(self.take()?))
    }

    fn three_bytes(&mut self) -> Result<u32, LoadError> {
        let [low, middle, high] = self.take()?;
        Ok(u32::from_le_bytes([low, middle, high, 0]))
    }

    /// Reads a byte and turns it into a value, or reports that it is out of range.
    fn code<T>(&mut self, value: impl FnOnce(u8) -> Option<T>) -> Result<T, LoadError> {
        let byte = self.byte()?;
        self.in_range(value(byte))
    }

    fn in_range<T>(&self, value: Option<T>) -> Result<T, LoadError> {
        value.ok_or_else(|| self.error(LoadFault::Range))
    }

    /// Reads the number of a record, which is above that of the record before.
    fn number<T>(
        &mut self,
        last: &mut Option<u8>,
        value: impl FnOnce(u8) -> Option<T>,
    ) -> Result<T, LoadError> {
        let number = self.byte()?;
        let value = self.in_range(value(number))?;
        if last.is_some_and(|last| last >= number) {
            return Err(self.error(LoadFault::Order));
        }
        *last = Some(number);
        Ok(value)
    }

    /// Reads the values of a module and hands each one on with its number.
    ///
    /// `curve` finds the curve of a number that the module has.
    fn values(
        &mut self,
        curve: &dyn Fn(u8) -> Option<Curve>,
        set: &mut dyn FnMut(u8, Norm),
    ) -> Result<(), LoadError> {
        for number in 0..self.byte()? {
            let stored = self.half_word()?;
            if stored != NO_VALUE {
                let curve = curve(number);
                let curve = curve.ok_or_else(|| self.error(LoadFault::UnknownParameter))?;
                set(number, self.in_range(value::read(curve, stored))?);
            }
        }
        Ok(())
    }

    fn amount(&mut self) -> Result<Amount, LoadError> {
        let steps = i16::from_le_bytes(self.take()?);
        self.in_range(Amount::new(steps).ok())
    }

    /// Reads the place and the number of a parameter of `patch`.
    fn parameter(&mut self, patch: &Patch) -> Result<ParameterIndex, LoadError> {
        let place = self.code(code::place)?;
        let number = self.byte()?;
        let parameter = patch.parameter(place, number);
        parameter.ok_or_else(|| self.error(LoadFault::UnknownParameter))
    }

    /// Leaves only the section to read.
    fn start_section(&mut self, length: u16) -> Result<(), LoadError> {
        let end = usize::from(self.position.offset) + usize::from(length);
        if end > self.position.length {
            return Err(self.error(LoadFault::Truncated));
        }
        self.position.end = end;
        Ok(())
    }

    fn end_section(&mut self) -> Result<(), LoadError> {
        if !self.is_at_end() {
            self.position.field = self.position.offset;
            return Err(self.error(LoadFault::TrailingBytes));
        }
        self.position.end = self.position.length;
        Ok(())
    }
}

struct Reader<'a> {
    input: Input<'a>,
    catalogue: &'a Catalogue,
    target: &'a mut dyn Target,
    state: &'a mut Reading,
}

impl Reader<'_> {
    /// Reads the next piece of a section with clips, or the next section.
    fn piece(&mut self) -> Result<(), LoadError> {
        let Some(mut clips) = self.state.clips.take() else {
            return self.section();
        };
        if let Some(mut clip) = clips.open {
            self.lane(&mut clip)?;
            let (count, all) = clip.lanes;
            clips.open = (count < all).then_some(clip);
        } else if self.input.is_at_end() {
            return self.input.end_section();
        } else {
            let clip = self.clip(&mut clips)?;
            clips.open = (clip.lanes.1 > 0).then_some(clip);
        }
        self.state.clips = Some(clips);
        Ok(())
    }

    fn section(&mut self) -> Result<(), LoadError> {
        let [code, reserved, low, high] = self.input.take::<SECTION_HEADER>()?;
        self.input.position.section = code;
        let section = Section::from_code(code);
        let section = section.ok_or_else(|| self.input.error(LoadFault::UnknownSection))?;
        let last = self.state.last;
        if last.is_none() && section != Section::Settings {
            return Err(self.input.error(LoadFault::MissingSection));
        }
        if last.is_some_and(|last| last >= code) {
            return Err(self.input.error(LoadFault::Order));
        }
        if reserved != 0 {
            return Err(self.input.error(LoadFault::Header));
        }
        self.state.last = Some(code);
        if section.track() != self.state.track
            && let Some(next) = section.track()
        {
            self.state.track = Some(next);
            self.target.start_track(next);
        }
        self.input.start_section(u16::from_le_bytes([low, high]))?;
        match section {
            Section::Settings => self.settings(),
            Section::Shared => self.shared(),
            Section::Tunings => self.tunings(),
            Section::Scenes => self.scenes(),
            Section::Modules(track) => self.modules(track),
            Section::Slots(_) => self.slots(),
            Section::Connections(_) => self.connections(),
            Section::Clips(track) => {
                self.state.clips = Some(Clips {
                    track,
                    last: None,
                    open: None,
                });
                return Ok(());
            }
            Section::Chops(track) => self.chops(track),
        }?;
        self.input.end_section()
    }

    fn settings(&mut self) -> Result<(), LoadError> {
        let input = &mut self.input;
        let tempo = input.half_word()?;
        let tempo = input.in_range(Tempo::new(tempo).ok())?;
        let settings = Settings::new().with_tempo(tempo);
        let grid = input.code(code::swing_grid)?;
        let settings = input.code(|share| settings.with_swing(grid, share).ok())?;
        let key = input.code(|key| Key::new(key).ok())?;
        let settings = settings.with_mode(key, input.code(code::mode)?);
        let settings = settings.with_quantization(input.code(code::quantization)?);
        let seed = u32::from_le_bytes(input.take()?);
        match input.byte()? {
            code::SEED_FROZEN => {}
            code::SEED_NEW_AT_START => return Err(input.error(LoadFault::LaterFeature)),
            _ => return Err(input.error(LoadFault::Range)),
        }
        self.target.set_settings(settings);
        self.edit(&Edit::Seed(seed), LoadFault::Range)
    }

    fn shared(&mut self) -> Result<(), LoadError> {
        let input = &mut self.input;
        let mut last = None;
        while !input.is_at_end() {
            let place = input.number(&mut last, |place| SharedPlace::new(place).ok())?;
            let kind = ModuleKind::new(input.byte()?);
            let module = self.catalogue.shared(place, kind);
            let module = module.and_then(|module| SharedModule::new(module).ok());
            let empty = module.ok_or_else(|| input.error(LoadFault::UnknownModule))?;
            let mut module = empty;
            input.values(&|number| empty.curve(number), &mut |number, value| {
                let _is_set = module.set(number, value).is_ok();
            })?;
            self.target.set_shared(place, module);
        }
        Ok(())
    }

    fn tunings(&mut self) -> Result<(), LoadError> {
        let mut last = None;
        while !self.input.is_at_end() {
            let index = |index| UserTuningIndex::new(index).ok();
            let index = self.input.number(&mut last, index)?;
            let mut offsets = [TuningOffset::ZERO; OCTAVE];
            for entry in &mut offsets {
                let tenths = i16::from_le_bytes(self.input.take()?);
                *entry = self.input.in_range(TuningOffset::new(tenths).ok())?;
            }
            let tuning = Edit::Tuning(index, Tuning::new(offsets));
            self.edit(&tuning, LoadFault::Range)?;
        }
        Ok(())
    }

    fn scenes(&mut self) -> Result<(), LoadError> {
        let mut last = None;
        while !self.input.is_at_end() {
            let scene = |scene| SceneIndex::new(scene).ok();
            let scene = self.input.number(&mut last, scene)?;
            for track in TrackIndex::all() {
                let launch = self.input.code(code::launch)?;
                self.edit(&Edit::Launch(scene, track, launch), LoadFault::Range)?;
            }
            let mode = match self.input.byte()?.checked_sub(1) {
                None => self.input.code(|mode| (mode == 0).then_some(None))?,
                Some(key) => {
                    let key = self.input.in_range(Key::new(key).ok())?;
                    Some((key, self.input.code(code::mode)?))
                }
            };
            self.edit(&Edit::SceneMode(scene, mode), LoadFault::Range)?;
        }
        Ok(())
    }

    fn modules(&mut self, track: TrackIndex) -> Result<(), LoadError> {
        let mut last = None;
        while !self.input.is_at_end() {
            let place = self.input.number(&mut last, code::module_place)?;
            let kind = ModuleKind::new(self.input.byte()?);
            let module = self.catalogue.module(place, kind);
            let module = module.ok_or_else(|| self.input.error(LoadFault::UnknownModule))?;
            if place == Place::Instrument {
                self.count_instrument(track, kind)?;
            }
            self.change(
                &PatchChange::Module(place, Some(module)),
                LoadFault::RefusedModule,
            )?;
            self.patch_values(place)?;
        }
        Ok(())
    }

    fn count_instrument(&mut self, track: TrackIndex, kind: ModuleKind) -> Result<(), LoadError> {
        let others = self.state.instruments.iter().flatten();
        let others = others.filter(|other| **other == kind).count();
        if others >= self.catalogue.tracks(kind) {
            return Err(self.input.error(LoadFault::TooManyTracks));
        }
        if let Some(entry) = self.state.instruments.get_mut(usize::from(track.number())) {
            *entry = Some(kind);
        }
        Ok(())
    }

    /// Reads the values of the module that the patch has in a place.
    fn patch_values(&mut self, place: Place) -> Result<(), LoadError> {
        for number in 0..self.input.byte()? {
            let stored = self.input.half_word()?;
            if stored == NO_VALUE {
                continue;
            }
            let patch = self.target.patch();
            let parameter = patch.parameter(place, number);
            let curve = parameter.and_then(|parameter| patch.descriptor(parameter));
            let curve = curve.map(Descriptor::curve);
            let (Some(parameter), Some(curve)) = (parameter, curve) else {
                return Err(self.input.error(LoadFault::UnknownParameter));
            };
            let value = self.input.in_range(value::read(curve, stored))?;
            let base = PatchChange::Base(parameter, value);
            self.change(&base, LoadFault::UnknownParameter)?;
        }
        Ok(())
    }

    fn slots(&mut self) -> Result<(), LoadError> {
        let mut last = None;
        while !self.input.is_at_end() {
            let slot = self.input.number(&mut last, code::slot)?;
            let kind = self.input.byte()?;
            let mut kinds = ModulatorKind::ALL.into_iter();
            let kind = kinds.find(|entry| entry.descriptor().kind().number() == kind);
            let kind = kind.ok_or_else(|| self.input.error(LoadFault::UnknownModule))?;
            let modulator = Modulator::new(kind, self.input.code(code::scope)?);
            self.change(&PatchChange::Slot(slot, Some(modulator)), LoadFault::Range)?;
            self.patch_values(Place::Slot(slot))?;
            if kind == ModulatorKind::Steps {
                self.input
                    .code(|count| (count == code::STEP_COUNT).then_some(()))?;
                for step in StepIndex::all() {
                    let step = PatchChange::Step(slot, step, self.input.amount()?);
                    self.change(&step, LoadFault::Range)?;
                }
            }
        }
        Ok(())
    }

    fn connections(&mut self) -> Result<(), LoadError> {
        let mut last = None;
        while !self.input.is_at_end() {
            let index = |index| ConnectionIndex::new(index).ok();
            let index = self.input.number(&mut last, index)?;
            let source = self.input.code(code::source)?;
            let scaling = self.input.code(|scaling| match scaling {
                0 => Some(None),
                scaling => code::source(scaling).map(Some),
            })?;
            let target = self.input.parameter(self.target.patch())?;
            let connection = Connection::new(source, target, self.input.amount()?);
            let connection = scaling.map_or(connection, |scaling| connection.scaled_by(scaling));
            let change = PatchChange::Connection(index, Some(connection));
            self.change(&change, LoadFault::RefusedConnection)?;
        }
        Ok(())
    }

    /// Reads a clip up to its last note.
    fn clip(&mut self, clips: &mut Clips) -> Result<OpenClip, LoadError> {
        let input = &mut self.input;
        let clip = input.number(&mut clips.last, |clip| ClipIndex::new(clip).ok())?;
        let clip = ClipId::new(clips.track, clip);
        let steps = input.code(|steps| StepCount::new(steps).ok())?;
        let length = input.code(code::step_length)?;
        let swing = input.code(code::clip_swing)?;
        let notes = input.code(|count| (usize::from(count) <= CLIP_NOTES).then_some(count))?;
        let lanes = input.code(|count| (usize::from(count) <= LANES).then_some(count))?;
        let settings = Edit::Settings(clip, ClipSettings::new(steps, length, swing));
        self.edit(&settings, LoadFault::Range)?;
        self.notes(clip, notes)?;
        Ok(OpenClip {
            id: clip,
            last: None,
            automated: [None; LANES],
            lanes: (0, lanes),
        })
    }

    fn notes(&mut self, clip: ClipId, count: u8) -> Result<(), LoadError> {
        self.state.used.chunks += usize::from(count).div_ceil(NOTES_PER_CHUNK);
        if self.state.used.chunks > NOTE_CHUNKS {
            return Err(self.input.error(LoadFault::PoolFull));
        }
        let (mut last, mut on_step): (Option<[u8; 2]>, usize) = (None, 0);
        for _ in 0..count {
            let bytes = self.input.take()?;
            let note = self.input.in_range(Note::from_bytes(bytes).ok())?;
            let order = code::note_order(&bytes);
            if last.is_some_and(|last| last >= order) {
                return Err(self.input.error(LoadFault::Order));
            }
            let is_same_step = last.is_some_and(|[step, _]| step == note.step().number());
            on_step = if is_same_step { on_step + 1 } else { 1 };
            if on_step > STEP_NOTES {
                return Err(self.input.error(LoadFault::StepFull));
            }
            last = Some(order);
            if note.micro_timing() != 0 || note.repeats() != Repeats::ONCE {
                return Err(self.input.error(LoadFault::LaterFeature));
            }
            self.edit(&Edit::Note(clip, note), LoadFault::StepFull)?;
        }
        Ok(())
    }

    fn lane(&mut self, clip: &mut OpenClip) -> Result<(), LoadError> {
        let lane = |lane| LaneIndex::new(lane).ok();
        let lane = self.input.number(&mut clip.last, lane)?;
        let parameter = self.input.parameter(self.target.patch())?;
        let descriptor = self.target.patch().descriptor(parameter);
        let descriptor = descriptor.filter(|entry| entry.access() != Access::Fixed);
        let is_free = !clip.automated.contains(&Some(parameter));
        let (Some(descriptor), true) = (descriptor, is_free) else {
            return Err(self.input.error(LoadFault::RefusedLane));
        };
        let (count, _) = &mut clip.lanes;
        if let Some(entry) = clip.automated.get_mut(usize::from(*count)) {
            *entry = Some(parameter);
        }
        *count += 1;
        let settings = self.lane_settings(parameter, descriptor.curve())?;
        let edit = Edit::Lane(clip.id, lane, Some(settings));
        self.edit(&edit, LoadFault::RefusedLane)?;
        self.lane_values(clip.id, lane, descriptor.curve())
    }

    fn lane_settings(
        &mut self,
        parameter: ParameterIndex,
        curve: Curve,
    ) -> Result<LaneSettings, LoadError> {
        let input = &mut self.input;
        let interpolation = input.code(code::interpolation)?;
        let phantom_step = input.code(|code| (code <= code::PHANTOM_VALUE).then_some(code))?;
        let own_value = input.half_word()?;
        let phantom_step = match (phantom_step, own_value) {
            (code::PHANTOM_WRAP, 0) => Some(PhantomStep::Wrap),
            (code::PHANTOM_HOLD, 0) => Some(PhantomStep::Hold),
            (code::PHANTOM_VALUE, stored) => value::read(curve, stored).map(PhantomStep::Value),
            _ => None,
        };
        let phantom_step = input.in_range(phantom_step)?;
        Ok(LaneSettings::new(parameter, interpolation, phantom_step))
    }

    fn lane_values(
        &mut self,
        clip: ClipId,
        lane: LaneIndex,
        curve: Curve,
    ) -> Result<(), LoadError> {
        let steps = u64::from_le_bytes(self.input.take::<{ CLIP_STEPS / 8 }>()?);
        let pages = steps.to_le_bytes();
        let (pages, _) = pages.as_chunks::<{ STEPS_PER_PAGE / 8 }>();
        self.state.used.pages += pages.iter().filter(|page| **page != [0; 2]).count();
        if self.state.used.pages > LANE_PAGES {
            return Err(self.input.error(LoadFault::PoolFull));
        }
        for step in ClipStep::all().filter(|step| steps >> step.number() & 1 != 0) {
            let stored = self.input.half_word()?;
            let value = self.input.in_range(value::read(curve, stored))?;
            let edit = Edit::Value(clip, lane, step, Some(value));
            self.edit(&edit, LoadFault::PoolFull)?;
        }
        Ok(())
    }

    fn chops(&mut self, track: TrackIndex) -> Result<(), LoadError> {
        let instrument = self.state.instruments.get(usize::from(track.number()));
        let instrument = instrument.copied().flatten();
        if !instrument.is_some_and(|kind| self.catalogue.has_chops(kind)) {
            return Err(self.input.error(LoadFault::RefusedChops));
        }
        let mut last = None;
        while !self.input.is_at_end() {
            let input = &mut self.input;
            let number = input.number(&mut last, |number| {
                (usize::from(number) < Chops::COUNT).then_some(number)
            })?;
            let recording =
                input.code(|recording| (recording < Chop::MAX_RECORDINGS).then_some(recording))?;
            let (start, end) = (input.three_bytes()?, input.three_bytes()?);
            let chop = input.in_range(Chop::new(recording, start, end).ok())?;
            self.target.set_chop(number, chop);
        }
        Ok(())
    }

    fn change(&mut self, change: &PatchChange, fault: LoadFault) -> Result<(), LoadError> {
        if self.target.patch().apply(change).is_ok() {
            Ok(())
        } else {
            Err(self.input.error(fault))
        }
    }

    fn edit(&mut self, edit: &Edit, fault: LoadFault) -> Result<(), LoadError> {
        if self.target.edit(edit) {
            Ok(())
        } else {
            Err(self.input.error(fault))
        }
    }
}
