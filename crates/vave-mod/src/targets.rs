use core::ops::Range;

use crate::{
    CONNECTIONS, Connection, Descriptor, LANES, MACROS, MacroIndex, PARAMETERS, ParameterIndex,
    Patch, Place, SLOT_PARAMETERS, SLOTS, Scope, Segment, SlotIndex, Sum, VOICES,
    counts::{TARGETS, VOICE_TARGETS},
    curve::PreparedCurve,
    place::{macro_number, macro_parameter},
    source::{SourceIndex, Sources, VoiceSources},
    voice::Voices,
};

/// An optional position in a table of fewer than 255 items, in one byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry(u8);

impl Entry {
    pub(crate) const NONE: Self = Self(u8::MAX);

    pub(crate) fn new(position: usize) -> Self {
        u8::try_from(position).map_or(Self::NONE, Self)
    }

    #[inline]
    pub(crate) fn position(self) -> Option<usize> {
        (self != Self::NONE).then_some(usize::from(self.0))
    }
}

/// A set of parameters.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ParameterSet([u32; PARAMETERS.div_ceil(32)]);

impl ParameterSet {
    const EMPTY: Self = Self([0; PARAMETERS.div_ceil(32)]);

    fn insert(&mut self, parameter: ParameterIndex) {
        let position = parameter.position();
        if let Some(word) = self.0.get_mut(position / 32) {
            *word |= 1 << (position % 32);
        }
    }

    fn without(mut self, other: &Self) -> Self {
        for (word, other) in self.0.iter_mut().zip(other.0) {
            *word &= !other;
        }
        self
    }

    fn contains(&self, parameter: ParameterIndex) -> bool {
        let position = parameter.position();
        let word = self.0.get(position / 32);
        word.is_some_and(|word| word >> (position % 32) & 1 != 0)
    }

    /// Returns the parameters in ascending order.
    pub(crate) fn iter(self) -> impl Iterator<Item = ParameterIndex> {
        (0..).step_by(32).zip(self.0).flat_map(|(first, mut word)| {
            core::iter::from_fn(move || {
                let bit = u16::try_from(word.trailing_zeros()).ok()?;
                word = word.checked_sub(1)? & word;
                ParameterIndex::new(first + bit).ok()
            })
        })
    }
}

/// Positions in a table of at most 255 items.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    start: u8,
    end: u8,
}

impl Span {
    const EMPTY: Self = Self { start: 0, end: 0 };

    #[inline]
    pub(crate) const fn is_empty(self) -> bool {
        self.start == self.end
    }

    #[inline]
    pub(crate) fn range(self) -> Range<usize> {
        usize::from(self.start)..usize::from(self.end)
    }
}

/// A connection whose sources are resolved.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Link {
    amount: f32,
    source: SourceIndex,
    scaling: SourceIndex,
}

impl Link {
    const UNUSED: Self = Self {
        amount: 0.0,
        source: SourceIndex::ONE,
        scaling: SourceIndex::ONE,
    };

    /// Adds a value of a note as it is.
    const fn of_note(value: SourceIndex) -> Self {
        Self {
            amount: 1.0,
            source: value,
            scaling: SourceIndex::ONE,
        }
    }

    fn new(connection: Connection) -> Self {
        Self {
            amount: connection.amount().to_f32(),
            source: SourceIndex::of(connection.source()),
            scaling: connection
                .scaling()
                .map_or(SourceIndex::ONE, SourceIndex::of),
        }
    }

    /// Adds what the link carries to `sum`.
    #[inline]
    fn add(self, sum: Sum, sources: &Sources) -> Sum {
        let scaling = sources.read(self.scaling);
        sum.connection(self.amount, sources.read(self.source), Some(scaling))
    }

    /// Adds what the link carries for each voice to the sum in its column.
    #[inline]
    fn add_each(self, sums: &mut [Sum], sources: &VoiceSources) {
        let columns = sums.iter_mut().zip(sources.of(self.source));
        if self.scaling == SourceIndex::ONE {
            for (sum, source) in columns {
                *sum = sum.connection(self.amount, *source, None);
            }
        } else {
            for ((sum, source), scaling) in columns.zip(sources.of(self.scaling)) {
                *sum = sum.connection(self.amount, *source, Some(*scaling));
            }
        }
    }
}

/// The links of a target, in the order of the patch.
///
/// Most targets have one link, so the first one needs no other table.
#[derive(Clone, Copy, Debug)]
struct Links {
    /// Carries nothing if the target has no link.
    first: Link,
    others: Span,
    count: u8,
}

impl Links {
    const NONE: Self = Self {
        first: Link::UNUSED,
        others: Span::EMPTY,
        count: 0,
    };

    const fn is_empty(self) -> bool {
        self.count == 0
    }

    /// Empties the links and gives the counted ones after the first their places
    /// from `next` on, which passes them.
    fn reserve(&mut self, next: &mut u8) {
        let others = Span {
            start: *next,
            end: *next,
        };
        *next += self.count.saturating_sub(1);
        *self = Self {
            others,
            ..Self::NONE
        };
    }

    /// Adds a link, which goes into the table of the others unless it is the first
    /// one.
    fn push(&mut self, link: Link, table: &mut [Link; CONNECTIONS]) {
        if self.is_empty() {
            self.first = link;
        } else if let Some(entry) = table.get_mut(usize::from(self.others.end)) {
            *entry = link;
            self.others.end += 1;
        }
        self.count += 1;
    }

    /// Returns the links after the first one.
    #[inline]
    fn others(self, table: &[Link; CONNECTIONS]) -> &[Link] {
        if self.others.is_empty() {
            &[]
        } else {
            table.get(self.others.range()).unwrap_or_default()
        }
    }

    /// Adds what the links carry for the whole track to `sum`.
    #[inline]
    fn add(self, table: &[Link; CONNECTIONS], sum: Sum, sources: &Sources) -> Sum {
        let sum = self.first.add(sum, sources);
        self.others(table)
            .iter()
            .fold(sum, |sum, link| link.add(sum, sources))
    }
}

/// A parameter that a connection or a note moves, and what moves it for the whole
/// track.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Target {
    curve: PreparedCurve,
    /// The base value, or the value of the lane while one moves the parameter.
    start: Sum,
    parameter: ParameterIndex,
    links: Links,
    /// The position among the targets that differ between voices.
    pub(crate) voice_row: Entry,
}

impl Target {
    const UNUSED: Self = Self {
        curve: PreparedCurve::ZERO,
        start: Sum::new(0.0),
        parameter: ParameterIndex::FIRST,
        links: Links::NONE,
        voice_row: Entry::NONE,
    };
}

/// What moves a target for each voice, after everything that moves it for the
/// track.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VoiceTarget {
    curve: PreparedCurve,
    /// The sum of everything that moves it for the track.
    start: Sum,
    pub(crate) parameter: ParameterIndex,
    links: Links,
    /// Whether nothing but a note moves it.
    follows_note: bool,
    /// Whether its start has changed since the last tick.
    is_new: bool,
}

impl VoiceTarget {
    const UNUSED: Self = Self {
        curve: PreparedCurve::ZERO,
        start: Sum::new(0.0),
        parameter: ParameterIndex::FIRST,
        links: Links::NONE,
        follows_note: false,
        is_new: true,
    };

    #[inline]
    const fn set_start(&mut self, start: Sum) {
        self.start = start;
        self.is_new = true;
    }

    /// Writes the value for each voice that sounds over `values`, which has a place
    /// for each of them.
    #[inline]
    fn evaluate(&self, table: &[Link; CONNECTIONS], sources: &VoiceSources, values: &mut [f32]) {
        let first = self.links.first;
        if self.links.others.is_empty() && first.scaling == SourceIndex::ONE {
            let sums = sources.of(first.source).iter();
            let sums = sums.map(|source| self.start.connection(first.amount, *source, None));
            self.curve.apply_each(sums, values);
            return;
        }
        let mut sums = [self.start; VOICES];
        let sums = sums.get_mut(..values.len()).unwrap_or_default();
        first.add_each(sums, sources);
        for link in self.links.others(table) {
            link.add_each(sums, sources);
        }
        self.curve.apply_each(sums.iter().copied(), values);
    }
}

/// Where the value of a lane goes.
#[derive(Clone, Copy, Debug)]
pub(crate) enum LaneRole {
    /// Nothing else moves the parameter.
    Alone,
    /// The parameter has this position among the targets that differ between
    /// voices, and nothing else moves it for the whole track.
    Voices(Entry),
    /// Connections add to the value for the whole track.
    Linked(u8),
    Macro(MacroIndex),
    /// As `Alone` or `Voices`, for a parameter of a modulator.
    Slot(SlotIndex, Entry),
}

/// What has changed since the last tick, besides the targets.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moved {
    /// Whether a note has started.
    pub(crate) notes: bool,
    pub(crate) macros: bool,
    /// One bit for each slot whose parameters have moved.
    slots: u8,
}

impl Moved {
    pub(crate) const NOTHING: Self = Self {
        notes: false,
        macros: false,
        slots: 0,
    };

    pub(crate) const EVERYTHING: Self = Self {
        notes: true,
        macros: true,
        slots: u8::MAX,
    };

    pub(crate) fn insert(&mut self, slot: SlotIndex) {
        self.slots |= 1 << slot.number();
    }

    pub(crate) fn contains(self, slot: SlotIndex) -> bool {
        self.slots >> slot.number() & 1 != 0
    }
}

/// A parameter that a lane moves.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LaneTarget {
    pub(crate) curve: PreparedCurve,
    pub(crate) parameter: ParameterIndex,
    pub(crate) role: LaneRole,
}

/// The targets among the parameters of one slot, or among all others.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SlotTargets {
    /// Those that connections move for the whole track.
    pub(crate) track: Span,
    pub(crate) voice: Span,
}

impl SlotTargets {
    const EMPTY: Self = Self {
        track: Span::EMPTY,
        voice: Span::EMPTY,
    };
}

/// The parameters that a connection or a note moves, with everything that a
/// control tick needs to compute them, and the lanes.
///
/// The patch changes rarely, so the amounts, the sources, and the base values are
/// prepared here. A target keeps a copy of its curve, because the descriptors lie
/// in flash, where a read can take hundreds of cycles.
///
/// The lanes are resolved on their own, because a change of clip replaces them on
/// every track at once. A parameter that no connection moves for the whole track
/// costs nothing there: its value and the start of its sums change only with its
/// base value or its lane.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Targets {
    linked: ParameterSet,
    by_parameter: [Entry; PARAMETERS],
    /// The linked targets in ascending order of their parameters, and then those
    /// that differ only between voices.
    list: [Target; TARGETS],
    pub(crate) voice_list: [VoiceTarget; VOICE_TARGETS],
    links: [Link; CONNECTIONS],
    pub(crate) lanes: [Option<LaneTarget>; LANES],
    pub(crate) slots: [SlotTargets; SLOTS],
    /// The targets that are no parameters of slots.
    pub(crate) sounds: SlotTargets,
    pub(crate) macros: [Sum; MACROS],
    /// The sources that a connection reads for each voice, one bit for each.
    pub(crate) voice_sources: u32,
}

impl Targets {
    pub(crate) const EMPTY: Self = Self {
        linked: ParameterSet::EMPTY,
        by_parameter: [Entry::NONE; PARAMETERS],
        list: [Target::UNUSED; TARGETS],
        voice_list: [VoiceTarget::UNUSED; VOICE_TARGETS],
        links: [Link::UNUSED; CONNECTIONS],
        lanes: [None; LANES],
        slots: [SlotTargets::EMPTY; SLOTS],
        sounds: SlotTargets::EMPTY,
        macros: [Sum::new(0.0); MACROS],
        voice_sources: 0,
    };

    /// Computes targets that connections move for the whole track, and hands the
    /// sums on to the voices.
    #[inline]
    pub(crate) fn evaluate_track(
        &mut self,
        targets: Span,
        sources: &Sources,
        values: &mut [f32; PARAMETERS],
    ) {
        for target in self.list.get(targets.range()).unwrap_or_default() {
            let sum = target.links.add(&self.links, target.start, sources);
            if let Some(value) = values.get_mut(target.parameter.position()) {
                *value = target.curve.apply(sum);
            }
            let row = target.voice_row.position();
            if let Some(target) = row.and_then(|row| self.voice_list.get_mut(row)) {
                target.set_start(sum);
            }
        }
    }

    /// Computes targets for each voice that sounds. The value of a parameter that
    /// only a note moves stays as it is, unless `notes_are_new`.
    #[inline]
    pub(crate) fn evaluate_voices(
        &mut self,
        targets: Span,
        notes_are_new: bool,
        voices: &mut Voices,
    ) {
        let count = voices.count();
        if count == 0 {
            return;
        }
        let rows = voices.values.get_mut(targets.range()).unwrap_or_default();
        let list = self.voice_list.get_mut(targets.range()).unwrap_or_default();
        for (target, values) in list.iter_mut().zip(rows) {
            if target.follows_note && !target.is_new && !notes_are_new {
                continue;
            }
            target.is_new = false;
            let values = values.get_mut(..count).unwrap_or_default();
            target.evaluate(&self.links, &voices.sources, values);
        }
    }

    /// Leaves every parameter without a target until [`rebuild`](Self::rebuild).
    pub(crate) fn detach(&mut self) {
        self.by_parameter = [Entry::NONE; PARAMETERS];
    }

    /// Prepares the targets of `patch`, and returns the parameters that no
    /// connection moves any more for the whole track.
    ///
    /// The lanes have to be resolved afterwards.
    pub(crate) fn rebuild(&mut self, patch: &Patch) -> ParameterSet {
        let before = self.linked;
        for (number, start) in MacroIndex::all().zip(&mut self.macros) {
            let base = macro_parameter(number).map(|parameter| patch.base(parameter));
            *start = Sum::from(base.unwrap_or_default());
        }
        self.list_targets(patch);
        before.without(&self.linked)
    }

    /// Connects the lanes of `patch` to what they move, and returns the parameters
    /// that no lane moves any more, unless a connection moves them for the whole
    /// track.
    pub(crate) fn resolve_lanes(&mut self, patch: &Patch) -> [Option<ParameterIndex>; LANES] {
        let before = self.lanes.map(|lane| lane.map(|lane| lane.parameter));
        for parameter in before.into_iter().flatten() {
            self.set_start(parameter, Sum::from(patch.base(parameter)));
        }
        for (index, lane) in patch.lanes().iter().enumerate() {
            let target = lane.map(|lane| LaneTarget {
                curve: prepared_curve(patch, lane.parameter()),
                parameter: lane.parameter(),
                role: self.role(lane.parameter()),
            });
            if let Some(entry) = self.lanes.get_mut(index) {
                *entry = target;
            }
        }
        before.map(|parameter| {
            let has_lane = |parameter| {
                let mut lanes = self.lanes.iter().flatten();
                lanes.any(|lane| lane.parameter == parameter)
            };
            parameter.filter(|parameter| {
                let is_linked = self.of(*parameter).is_some_and(|it| !it.links.is_empty());
                !is_linked && !has_lane(*parameter)
            })
        })
    }

    fn role(&self, parameter: ParameterIndex) -> LaneRole {
        let index = self.by_parameter.get(parameter.position());
        let index = index.copied().unwrap_or(Entry::NONE);
        let target = index.position().and_then(|index| self.list.get(index));
        if target.is_some_and(|target| !target.links.is_empty()) {
            return LaneRole::Linked(index.0);
        }
        if let Some(number) = macro_number(parameter) {
            return LaneRole::Macro(number);
        }
        let row = target.map_or(Entry::NONE, |target| target.voice_row);
        match Place::of(parameter) {
            Place::Slot(slot) => LaneRole::Slot(slot, row),
            Place::Instrument | Place::Insert(_) | Place::NoteEffects | Place::Channel => row
                .position()
                .map_or(LaneRole::Alone, |_| LaneRole::Voices(row)),
        }
    }

    /// Hands on the value of each lane, or the base value while the lane does not
    /// move, and moves the lane one tick ahead.
    pub(crate) fn evaluate_lanes(
        &mut self,
        patch: &Patch,
        segments: &mut [Option<Segment>; LANES],
        values: &mut [f32; PARAMETERS],
        moved: &mut Moved,
    ) {
        for (lane, segment) in self.lanes.iter().zip(segments) {
            let Some(lane) = lane else {
                continue;
            };
            let value = if let Some(segment) = segment {
                let value = segment.value();
                segment.advance();
                Sum::new(value)
            } else {
                Sum::from(patch.base(lane.parameter))
            };
            if let LaneRole::Linked(index) = lane.role {
                if let Some(target) = self.list.get_mut(usize::from(index)) {
                    target.start = value;
                }
                continue;
            }
            if let Some(entry) = values.get_mut(lane.parameter.position()) {
                *entry = lane.curve.apply(value);
            }
            let row = match lane.role {
                LaneRole::Alone | LaneRole::Linked(_) => continue,
                LaneRole::Voices(row) => row,
                LaneRole::Slot(slot, row) => {
                    moved.insert(slot);
                    row
                }
                LaneRole::Macro(number) => {
                    if let Some(entry) = self.macros.get_mut(number.position()) {
                        *entry = value;
                    }
                    moved.macros = true;
                    continue;
                }
            };
            let row = row.position();
            if let Some(target) = row.and_then(|row| self.voice_list.get_mut(row)) {
                target.set_start(value);
            }
        }
    }

    /// Returns what the connections add to a parameter for the whole track.
    pub(crate) fn modulation(&self, parameter: ParameterIndex, sources: &Sources) -> f32 {
        self.of(parameter).map_or(0.0, |target| {
            let links = target.links;
            links.add(&self.links, Sum::new(0.0), sources).unlimited()
        })
    }

    /// Returns whether a connection with an amount other than 0 moves a parameter for the
    /// whole track and reads one of `sources` or is scaled by one. `sources` has one bit for
    /// each source.
    pub(crate) fn reads(&self, parameter: ParameterIndex, sources: u32) -> bool {
        let reads = |link: &Link| {
            link.amount != 0.0 && (link.source.bit() | link.scaling.bit()) & sources != 0
        };
        self.of(parameter).is_some_and(|target| {
            let links = &target.links;
            reads(&links.first) || links.others(&self.links).iter().any(reads)
        })
    }

    /// Returns the target of a parameter, if a connection or a note moves it.
    #[inline]
    pub(crate) fn of(&self, parameter: ParameterIndex) -> Option<&Target> {
        let index = self.by_parameter.get(parameter.position())?.position()?;
        self.list.get(index)
    }

    /// Sets where the sum of a parameter starts, for the track and for its voices.
    pub(crate) fn set_start(&mut self, parameter: ParameterIndex, start: Sum) {
        if let Some(target) = self.entry(parameter) {
            target.start = start;
            let row = target.voice_row.position();
            if let Some(target) = row.and_then(|row| self.voice_list.get_mut(row)) {
                target.set_start(start);
            }
        }
        let number = macro_number(parameter);
        if let Some(entry) = number.and_then(|number| self.macros.get_mut(number.position())) {
            *entry = start;
        }
    }

    fn entry(&mut self, parameter: ParameterIndex) -> Option<&mut Target> {
        let index = self.by_parameter.get(parameter.position())?.position()?;
        self.list.get_mut(index)
    }

    fn list_targets(&mut self, patch: &Patch) {
        for target in &self.list {
            if let Some(entry) = self.by_parameter.get_mut(target.parameter.position()) {
                *entry = Entry::NONE;
            }
        }
        let connections = patch.connections();
        let mut scopes = [Scope::Track; CONNECTIONS];
        let (mut linked, mut voiced) = (ParameterSet::EMPTY, ParameterSet::EMPTY);
        for (connection, scope) in connections.iter().zip(&mut scopes) {
            let Some(connection) = *connection else {
                continue;
            };
            if patch.runs_per_voice(connection) {
                *scope = Scope::Voice;
                voiced.insert(connection.target());
            } else {
                linked.insert(connection.target());
            }
        }
        for parameter in patch.note_targets().iter().flatten() {
            voiced.insert(*parameter);
        }
        self.linked = linked;

        let mut linked_count = 0;
        self.list.fill(Target::UNUSED);
        let parameters = linked.iter().chain(voiced.without(&linked).iter());
        for ((index, target), parameter) in self.list.iter_mut().enumerate().zip(parameters) {
            *target = Target {
                curve: prepared_curve(patch, parameter),
                start: Sum::from(patch.base(parameter)),
                parameter,
                ..Target::UNUSED
            };
            if let Some(entry) = self.by_parameter.get_mut(parameter.position()) {
                *entry = Entry::new(index);
            }
            linked_count += usize::from(linked.contains(parameter));
        }
        let mut rows = 0;
        for parameter in voiced.iter() {
            let Some(target) = self.entry(parameter) else {
                continue;
            };
            target.voice_row = Entry::new(rows);
            let row = VoiceTarget {
                curve: target.curve,
                start: target.start,
                parameter,
                ..VoiceTarget::UNUSED
            };
            if let Some(entry) = self.voice_list.get_mut(rows) {
                *entry = row;
                rows += 1;
            }
        }
        self.list_links(patch, &scopes, rows);
        self.divide_by_slot(linked_count, rows);
    }

    /// Lists the links by target, first those of the track and then those of the
    /// voices.
    fn list_links(&mut self, patch: &Patch, scopes: &[Scope; CONNECTIONS], rows: usize) {
        let connections = patch.connections().iter().zip(scopes);
        let connections = || {
            let used = connections.clone();
            used.filter_map(|(connection, scope)| Some(((*connection)?, *scope)))
        };
        for (connection, scope) in connections() {
            if let Some(links) = self.links_of(connection, scope) {
                links.count += 1;
            }
        }
        for parameter in patch.note_targets().iter().flatten() {
            if let Some(target) = self.voice_target(*parameter) {
                target.links.count += 1;
            }
        }
        let mut next = 0;
        for target in &mut self.list {
            target.links.reserve(&mut next);
        }
        for target in self.voice_list.iter_mut().take(rows) {
            target.links.reserve(&mut next);
        }
        for (parameter, value) in patch.note_targets().iter().zip(SourceIndex::OFFSETS) {
            if let Some(target) = parameter.and_then(|parameter| self.voice_target(parameter)) {
                target.links.first = Link::of_note(value);
                target.links.count = 1;
                target.follows_note = true;
            }
        }
        self.voice_sources = 0;
        for (connection, scope) in connections() {
            let link = Link::new(connection);
            if scope == Scope::Voice {
                self.voice_sources |= link.source.bit() | link.scaling.bit();
            }
            if scope == Scope::Voice
                && let Some(target) = self.voice_target(connection.target())
            {
                target.follows_note = false;
            }
            if let Some(mut links) = self.links_of(connection, scope).copied() {
                links.push(link, &mut self.links);
                if let Some(entry) = self.links_of(connection, scope) {
                    *entry = links;
                }
            }
        }
    }

    fn voice_target(&mut self, parameter: ParameterIndex) -> Option<&mut VoiceTarget> {
        let row = self.of(parameter)?.voice_row.position()?;
        self.voice_list.get_mut(row)
    }

    fn links_of(&mut self, connection: Connection, scope: Scope) -> Option<&mut Links> {
        if scope == Scope::Voice {
            self.voice_target(connection.target())
                .map(|target| &mut target.links)
        } else {
            self.entry(connection.target())
                .map(|target| &mut target.links)
        }
    }

    fn divide_by_slot(&mut self, linked: usize, rows: usize) {
        let linked = self.list.iter().take(linked).map(|target| target.parameter);
        let voiced = self.voice_list.iter().take(rows);
        let mut linked = linked.peekable();
        let mut voiced = voiced.map(|target| target.parameter).peekable();
        let (mut track, mut voice) = (Span::EMPTY, Span::EMPTY);
        let mut take = |end: usize| {
            track.start = track.end;
            voice.start = voice.end;
            let is_inside = |parameter: &ParameterIndex| parameter.position() < end;
            while linked.next_if(is_inside).is_some() {
                track.end += 1;
            }
            while voiced.next_if(is_inside).is_some() {
                voice.end += 1;
            }
            SlotTargets { track, voice }
        };
        for (slot, targets) in (1..).zip(&mut self.slots) {
            *targets = take(slot * SLOT_PARAMETERS);
        }
        self.sounds = take(PARAMETERS);
    }
}

fn prepared_curve(patch: &Patch, parameter: ParameterIndex) -> PreparedCurve {
    let descriptor = patch.descriptor(parameter);
    descriptor.map_or(PreparedCurve::ZERO, |descriptor| {
        PreparedCurve::new(Descriptor::curve(descriptor))
    })
}
