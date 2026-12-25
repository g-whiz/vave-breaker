use vave_mod::{LANES, Lane, LaneIndex, PatchChange, Segment, SongPosition};

use crate::{
    ClipStart, Frame, LANE_SEGMENTS, LaneSegment, NOTE_ENDS, NOTE_STARTS, NoteEnd, NoteId,
    NoteNumber, NoteStart, TICKS, TRACKS, TickIndex, TrackIndex, TunedPitch, list::List,
};

const _: () = {
    assert!(size_of::<TrackOutput>() == 920);
    assert!(size_of::<BlockOutput>() == TRACKS * 920 + 16 + TICKS * size_of::<SongPosition>());
};

pub(crate) type Lanes = [Option<Lane>; LANES];

/// Something that a track of the engine does.
#[expect(
    clippy::exhaustive_enums,
    reason = "an engine that ignores an event plays the song wrongly"
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Applies a change to the patch of the track.
    Patch(PatchChange),
    /// Moves the song to a position without any time passing.
    Jump(SongPosition),
    /// Restarts the modulators that restart with the clip.
    ClipStart(ClipStart),
    /// Sets the movement of a lane, or ends it.
    Segment(LaneIndex, Option<Segment>),
    /// Ends a note.
    NoteEnd(NoteEnd),
    /// Starts a note.
    NoteStart(NoteStart),
}

/// The lanes of the clip that a track plays from a tick on.
#[derive(Clone, Copy, Debug)]
struct LaneSet {
    lanes: Lanes,
    tick: TickIndex,
}

/// Everything that a track does in a block.
#[derive(Clone, Debug)]
pub(crate) struct TrackOutput {
    /// The lanes of the clip that plays, if the engine needs them again, and those
    /// of a clip that starts.
    lanes: [Option<LaneSet>; 2],
    clip_start: ClipStart,
    segments: [Option<LaneSegment>; LANE_SEGMENTS],
    ends: List<NoteEnd, NOTE_ENDS>,
    starts: List<NoteStart, NOTE_STARTS>,
    has_clip_start: bool,
}

impl TrackOutput {
    const fn new() -> Self {
        let id = NoteId::new(0);
        let start = NoteStart::new(Frame::FIRST, id, NoteNumber::LOWEST, TunedPitch::LOWEST, 0);
        Self {
            lanes: [None; 2],
            clip_start: ClipStart::new(Frame::FIRST, SongPosition::START),
            segments: [None; LANE_SEGMENTS],
            ends: List::new(NoteEnd::new(Frame::FIRST, id)),
            starts: List::new(start),
            has_clip_start: false,
        }
    }

    fn clear(&mut self) {
        self.lanes = [None; 2];
        self.segments.fill(None);
        self.ends.clear();
        self.starts.clear();
        self.has_clip_start = false;
    }

    pub(crate) fn push_lanes(&mut self, tick: TickIndex, lanes: Lanes) {
        if let Some(place) = self.lanes.iter_mut().find(|place| place.is_none()) {
            *place = Some(LaneSet { lanes, tick });
        }
    }

    pub(crate) const fn has_lanes(&self) -> bool {
        self.lanes[0].is_some()
    }

    pub(crate) const fn set_clip_start(&mut self, start: ClipStart) {
        self.clip_start = start;
        self.has_clip_start = true;
    }

    pub(crate) fn push_segment(&mut self, segment: LaneSegment) {
        if let Some(place) = self.segments.iter_mut().find(|place| place.is_none()) {
            *place = Some(segment);
        }
    }

    pub(crate) fn push_end(&mut self, end: NoteEnd) {
        self.ends.push(end);
    }

    pub(crate) fn push_start(&mut self, start: NoteStart) {
        self.starts.push(start);
    }

    pub(crate) const fn has_all_starts(&self) -> bool {
        self.starts.is_full()
    }

    /// Removes the start of a note if it lies at `frame`, and returns whether it
    /// did.
    pub(crate) fn remove_start(&mut self, frame: Frame, id: NoteId) -> bool {
        let is_note = |start: &NoteStart| start.id() == id && start.frame() == frame;
        let place = self.starts().iter().rposition(is_note);
        place.and_then(|place| self.starts.remove(place)).is_some()
    }

    pub(crate) fn ends(&self) -> &[NoteEnd] {
        self.ends.as_slice()
    }

    pub(crate) fn starts(&self) -> &[NoteStart] {
        self.starts.as_slice()
    }

    pub(crate) fn starts_mut(&mut self) -> &mut [NoteStart] {
        self.starts.as_mut_slice()
    }

    fn lane_changes(&self) -> impl Iterator<Item = (TickIndex, PatchChange)> {
        self.lanes
            .into_iter()
            .flatten()
            .flat_map(|LaneSet { lanes, tick }| {
                let removals = LaneIndex::all().map(|index| PatchChange::Lane(index, None));
                let additions = LaneIndex::all()
                    .zip(lanes)
                    .filter(|(_, lane)| lane.is_some())
                    .map(|(index, lane)| PatchChange::Lane(index, lane));
                removals.chain(additions).map(move |change| (tick, change))
            })
    }

    #[inline]
    fn events(&self, tick: TickIndex) -> impl Iterator<Item = Event> {
        let lanes = self
            .lane_changes()
            .filter(move |(changed, _)| *changed == tick)
            .map(|(_, change)| Event::Patch(change));
        let clip_start = Some(self.clip_start)
            .filter(|start| self.has_clip_start && start.frame().tick() == tick)
            .map(Event::ClipStart);
        let segments = self
            .segments
            .iter()
            .flatten()
            .filter(move |segment| segment.tick() == tick)
            .map(|segment| Event::Segment(segment.lane(), segment.segment()));
        let notes = NoteEvents {
            ends: in_tick(self.ends(), tick, NoteEnd::frame),
            starts: in_tick(self.starts(), tick, NoteStart::frame),
        };
        lanes.chain(clip_start).chain(segments).chain(notes)
    }
}

/// What the engine does in the next block.
///
/// [`events`](Self::events) gives the events of a track in the order in which
/// the engine applies them. The value takes 3,728 bytes.
///
/// # Examples
///
/// ```
/// use vave_mod::Patch;
/// use vave_seq::{
///     BlockOutput, Event, Frames, Level, LiveNote, NoteNumber, NoteSource, Pitch, Sequencer,
///     Song, TickIndex, TrackIndex,
/// };
///
/// let (song, patches) = (Song::new(), [const { Patch::new() }; 4]);
/// let mut sequencer = Sequencer::new();
/// let mut output = BlockOutput::new();
///
/// sequencer.next_block(&song, &patches, &mut output);
///
/// let track = TrackIndex::new(0)?;
/// let pitch = Pitch::Note(NoteNumber::new(60)?);
/// let note = LiveNote::new(NoteSource::Key(7), pitch, Level::FULL);
/// sequencer.note_on(track, note, Frames::new(5))?;
/// sequencer.next_block(&song, &patches, &mut output);
///
/// let events = output.events(track, TickIndex::new(0)?);
/// let starts = events.filter(|event| matches!(event, Event::NoteStart(_)));
/// assert_eq!(starts.count(), 1);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct BlockOutput {
    tracks: [TrackOutput; TRACKS],
    positions: [SongPosition; TICKS],
    jump: SongPosition,
    seed: u32,
    has_jump: bool,
    has_seed: bool,
}

impl Default for BlockOutput {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockOutput {
    /// Creates an output without events.
    ///
    /// A constant or a static holds the result without the temporary copies that
    /// a call at run time puts on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tracks: [const { TrackOutput::new() }; TRACKS],
            positions: [SongPosition::START; TICKS],
            jump: SongPosition::START,
            seed: 0,
            has_jump: false,
            has_seed: false,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.tracks.iter_mut().for_each(TrackOutput::clear);
        self.has_jump = false;
        self.has_seed = false;
    }

    pub(crate) const fn set_seed(&mut self, seed: u32) {
        self.seed = seed;
        self.has_seed = true;
    }

    pub(crate) const fn set_jump(&mut self, position: SongPosition) {
        self.jump = position;
        self.has_jump = true;
    }

    pub(crate) fn set_position(&mut self, tick: TickIndex, position: SongPosition) {
        if let Some(entry) = self.positions.get_mut(tick.position()) {
            *entry = position;
        }
    }

    pub(crate) const fn tracks_mut(&mut self) -> &mut [TrackOutput; TRACKS] {
        &mut self.tracks
    }

    /// Returns the position at the end of a tick, which goes on while playback is
    /// stopped.
    #[must_use]
    pub fn position(&self, tick: TickIndex) -> SongPosition {
        self.positions
            .get(tick.position())
            .copied()
            .unwrap_or(SongPosition::START)
    }

    /// Returns the changes of this block to the patch of a track.
    ///
    /// [`events`](Self::events) also contains them. The owner of the patches that
    /// [`Sequencer::next_block`](crate::Sequencer::next_block) reads applies them
    /// before the next block.
    pub fn patch_changes(&self, track: TrackIndex) -> impl Iterator<Item = PatchChange> {
        let lanes = self
            .track(track)
            .into_iter()
            .flat_map(TrackOutput::lane_changes);
        self.seed_change(track)
            .into_iter()
            .chain(lanes.map(|(_, change)| change))
    }

    /// Returns the events of a track in a control tick, in the order in which the
    /// engine applies them.
    ///
    /// A new seed, a jump, new lanes, the start of a clip, and new movements of
    /// lanes come first and count for the whole tick. The ends and starts of notes
    /// follow in the order of their frames, and an end comes before a start in the
    /// same frame. The function is safe to call in the audio path.
    #[inline]
    pub fn events(&self, track: TrackIndex, tick: TickIndex) -> impl Iterator<Item = Event> {
        let is_first = tick == TickIndex::FIRST;
        let seed = self.seed_change(track).filter(|_| is_first);
        let jump = (is_first && self.has_jump).then_some(self.jump);
        let events = self
            .track(track)
            .into_iter()
            .flat_map(move |track| track.events(tick));
        seed.map(Event::Patch)
            .into_iter()
            .chain(jump.map(Event::Jump))
            .chain(events)
    }

    fn track(&self, track: TrackIndex) -> Option<&TrackOutput> {
        self.tracks.get(track.position())
    }

    fn seed_change(&self, track: TrackIndex) -> Option<PatchChange> {
        self.has_seed.then_some(PatchChange::Seed {
            project: self.seed,
            track: track.number(),
        })
    }
}

/// Returns the items of a tick from a list in the order of the frames.
fn in_tick<T: Copy>(items: &[T], tick: TickIndex, frame: impl Fn(T) -> Frame) -> &[T] {
    let start = items.partition_point(|item| frame(*item).tick() < tick);
    let end = items.partition_point(|item| frame(*item).tick() <= tick);
    items.get(start..end).unwrap_or(&[])
}

/// Merges ends and starts by their frames.
struct NoteEvents<'a> {
    ends: &'a [NoteEnd],
    starts: &'a [NoteStart],
}

impl Iterator for NoteEvents<'_> {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        let is_end_next = match (self.ends.first(), self.starts.first()) {
            (Some(end), Some(start)) => end.frame() <= start.frame(),
            (end, _) => end.is_some(),
        };
        if is_end_next {
            let (end, rest) = self.ends.split_first()?;
            self.ends = rest;
            Some(Event::NoteEnd(*end))
        } else {
            let (start, rest) = self.starts.split_first()?;
            self.starts = rest;
            Some(Event::NoteStart(*start))
        }
    }
}
