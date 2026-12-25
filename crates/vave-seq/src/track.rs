use vave_mod::{Access, Curve, LANES, Lane, LaneIndex, Patch};

use crate::{
    BlockTime, ClipId, ClipIndex, ClipStart, ClipView, FineOffset, Frame, Key, LaneSegment,
    LaneSpan, Launch, LiveNote, Mode, Note, NoteId, NoteStart, STEP_NOTES, SceneIndex, Song,
    SongTime, Swing, TickIndex, TickTime, TrackIndex,
    effects::{Automation, Effects, Scale},
    output::TrackOutput,
    playing::{Fill, Playing, Step},
    sounding::{SoundingNotes, Until},
    span::PlaceInClip,
};

/// The state of a track.
#[derive(Clone, Debug)]
pub(crate) struct Track {
    pub(crate) notes: SoundingNotes,
    pub(crate) playing: Option<Playing>,
    pub(crate) waiting: Option<Waiting>,
    /// The scene whose launch took effect last, unless the track got a later one
    /// by itself.
    pub(crate) scene: Option<SceneIndex>,
    automation: Automation,
    /// The movements of the lanes that the engine makes now.
    spans: [Option<LaneSpan>; LANES],
    /// The revision of the clip from which the lanes come.
    revision: u16,
    /// Whether the engine has lost the movements of the lanes.
    has_lost_lanes: bool,
}

/// A launch that waits for its time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Waiting {
    pub(crate) time: SongTime,
    /// The clip to start, or `None` to stop the track.
    pub(crate) clip: Option<ClipIndex>,
    /// The scene that the launch belongs to, if it is not one of the track alone.
    pub(crate) scene: Option<SceneIndex>,
}

impl Waiting {
    fn playing(self, context: &Context<'_>) -> Option<Playing> {
        let clip = self.clip?;
        let settings = context.clip(clip).settings();
        Some(Playing::new(clip, self.time, settings, context.swing))
    }
}

/// What the commands before a block do to the lanes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LaneRefresh {
    /// Lanes that no clip takes over end.
    pub(crate) is_cleared: bool,
    /// Lanes go on at another speed.
    pub(crate) has_new_tempo: bool,
}

impl LaneRefresh {
    pub(crate) const NONE: Self = Self {
        is_cleared: false,
        has_new_tempo: false,
    };
}

/// What a track reads while it computes a block.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Context<'a> {
    pub(crate) song: &'a Song,
    pub(crate) patch: &'a Patch,
    pub(crate) track: TrackIndex,
    pub(crate) block: BlockTime,
    /// The time of the pulse 0 of the block.
    pub(crate) start: SongTime,
    pub(crate) swing: Swing,
    pub(crate) mode: (Key, Mode),
    pub(crate) fill: Fill,
    pub(crate) refresh: LaneRefresh,
    pub(crate) is_running: bool,
}

/// A pulse and its place in the block.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pulse {
    pub(crate) time: SongTime,
    /// The count of pulses that no command changes.
    pub(crate) count: u32,
    pub(crate) frame: Frame,
}

impl Track {
    pub(crate) const fn new() -> Self {
        Self {
            notes: SoundingNotes::new(),
            playing: None,
            waiting: None,
            scene: None,
            automation: Automation::NONE,
            spans: [None; LANES],
            revision: 0,
            has_lost_lanes: false,
        }
    }

    /// Lets the clip that plays begin again at the start of the song, unless a
    /// launch replaces it there.
    pub(crate) fn restart(&mut self) {
        self.waiting = self.waiting.or_else(|| {
            self.playing.map(|playing| Waiting {
                time: SongTime::START,
                clip: Some(playing.clip),
                scene: self.scene,
            })
        });
    }

    /// Returns the key and the mode for the notes that start now.
    pub(crate) fn scale(&self, patch: &Patch, project: (Key, Mode)) -> Scale {
        Scale::new(patch, &self.automation, project)
    }

    /// Returns what the waiting launch will do.
    pub(crate) fn launch(&self) -> Launch {
        self.waiting.map_or(Launch::Keep, |waiting| {
            waiting.clip.map_or(Launch::Stop, Launch::Start)
        })
    }

    /// Makes the next block send every movement again.
    pub(crate) const fn resend_lanes(&mut self) {
        self.has_lost_lanes = true;
    }

    /// Computes what the lanes do in a tick, whose first pulse that has not
    /// played lies at `first_pulse`.
    ///
    /// A lane gets a segment for each of its movements. The first tick also sends
    /// what an edit, a new swing, or a new tempo changes. In a block that starts a
    /// clip, the lanes of the old one do nothing, unless the engine has lost them.
    /// A lane therefore gets at most two segments in a block.
    pub(crate) fn move_lanes(
        &mut self,
        context: &Context<'_>,
        (tick, time): (TickIndex, TickTime),
        first_pulse: SongTime,
        output: &mut TrackOutput,
    ) {
        let is_first = tick == TickIndex::FIRST;
        let is_lost = core::mem::take(&mut self.has_lost_lanes);
        let is_at = |launch: &Waiting, pulse: SongTime| pulse.pulses_since(launch.time) >= 0;
        let end_of_block = context.start.plus(context.block.last_pulse());
        let launch = self
            .waiting
            .filter(|launch| context.is_running && is_at(launch, end_of_block));
        let launch_now = launch.filter(|launch| is_at(launch, time.last_pulse()));

        if is_first && context.refresh.is_cleared && launch_now.is_none() {
            self.automation = Automation::NONE;
            self.clear_lanes(context, tick, output);
        }
        if !context.is_running {
            return;
        }
        let is_moved = is_first
            && self.playing.as_mut().is_some_and(|playing| {
                let settings = context.clip(playing.clip).settings();
                playing.update(settings, context.swing, first_pulse)
            });
        if let Some(launch) = launch_now {
            self.start_lanes(context, (tick, time), launch, output);
        }
        let Some(playing) = self.playing else {
            return;
        };
        if launch.is_some() {
            if is_lost && launch_now.is_none() {
                self.restore_lanes(context, &playing, (tick, time), output);
            }
            return;
        }
        if !is_first {
            self.send_segments(context, &playing, (tick, time), Search::Ended, output);
            return;
        }

        let clip = context.clip(playing.clip);
        let is_edited = self.revision != clip.revision();
        let search = if context.update_lanes(clip, tick, output) || is_lost {
            Search::New
        } else if is_edited || is_moved {
            Search::All
        } else {
            Search::Ended
        };
        self.revision = clip.revision();
        if search != Search::Ended {
            self.automation = Automation::new(context.patch, clip, playing.current_step());
        }
        self.send_segments(context, &playing, (tick, time), search, output);
    }

    /// Plays what lies at a pulse: the ends of notes, a launch, and a step.
    pub(crate) fn play_pulse(
        &mut self,
        context: &Context<'_>,
        pulse: Pulse,
        output: &mut TrackOutput,
    ) {
        self.notes.advance_to(pulse.frame, output);
        self.notes.end_due(pulse.count, pulse.frame, output);
        if !context.is_running {
            return;
        }
        let launch = self
            .waiting
            .take_if(|launch| pulse.time.pulses_since(launch.time) >= 0);
        if let Some(launch) = launch {
            self.notes.end_sequenced(pulse.frame, output);
            self.playing = launch.playing(context);
            self.scene = launch.scene;
            self.automation = self.playing.map_or(Automation::NONE, |playing| {
                let clip = context.clip(playing.clip);
                Automation::new(context.patch, clip, playing.current_step())
            });
        }
        let playing = self.playing.as_mut();
        if let Some(step) = playing.and_then(|playing| playing.take_step(pulse.time)) {
            self.play_step(context, step, pulse, output);
        }
    }

    /// Starts a note that the user plays.
    pub(crate) fn play_live(
        &mut self,
        context: &Context<'_>,
        note: LiveNote,
        (frame, count): (Frame, u32),
        output: &mut TrackOutput,
    ) {
        let effects = self.effects(context);
        let Some(number) = effects.note(note.pitch()) else {
            return;
        };
        let pitch = effects.pitch(number, FineOffset::ZERO);
        let start =
            NoteStart::new(frame, NoteId::new(0), number, pitch, count).with_level(note.level());
        let until = Until::Release(note.source());
        self.notes.start(until, start, output);
    }

    fn play_step(
        &mut self,
        context: &Context<'_>,
        step: Step,
        pulse: Pulse,
        output: &mut TrackOutput,
    ) {
        let Some(playing) = self.playing else {
            return;
        };
        let id = ClipId::new(context.track, playing.clip);
        let clip = context.song.clip(id);
        self.automation = Automation::new(context.patch, clip, step.number);
        let effects = self.effects(context);
        let seed = context.song.seed();
        let notes = clip
            .notes()
            .filter(|note| note.step() == step.number && step.plays(*note, id, seed, context.fill));
        for note in by_pitch(notes).into_iter().flatten() {
            let Some(number) = effects.note(note.pitch()) else {
                continue;
            };
            let pitch = effects.pitch(number, note.fine_offset());
            let count = step.note_count(note, id);
            let start = NoteStart::new(pulse.frame, NoteId::new(0), number, pitch, count)
                .with_level(note.level())
                .with_pan(note.pan())
                .with_engine_value(note.engine_value());
            let duration = playing.duration(step, note);
            let until = Until::Pulse(pulse.count.wrapping_add(duration));
            self.notes.start(until, start, output);
        }
    }

    fn effects<'a>(&self, context: &Context<'a>) -> Effects<'a> {
        Effects::new(context.song, context.patch, &self.automation, context.mode)
    }

    /// Sends the movements that go on until a launch later in the block.
    fn restore_lanes(
        &self,
        context: &Context<'_>,
        playing: &Playing,
        (tick, time): (TickIndex, TickTime),
        output: &mut TrackOutput,
    ) {
        let clip = context.clip(playing.clip);
        context.update_lanes(clip, tick, output);
        for (index, span) in LaneIndex::all().zip(self.spans) {
            if let Some(span) = span.filter(|_| context.lane(clip, index).is_some()) {
                output.push_segment(LaneSegment::new(tick, index, Some(span.segment(time))));
            }
        }
    }

    /// Moves the lanes from the old clip to that of a launch.
    fn start_lanes(
        &mut self,
        context: &Context<'_>,
        (tick, time): (TickIndex, TickTime),
        launch: Waiting,
        output: &mut TrackOutput,
    ) {
        let Some(playing) = launch.playing(context) else {
            self.clear_lanes(context, tick, output);
            return;
        };
        let clip = context.clip(playing.clip);
        context.update_lanes(clip, tick, output);
        self.revision = clip.revision();
        let pulse = launch.time.pulses_since(context.start);
        let frame = u32::try_from(pulse)
            .ok()
            .and_then(|pulse| context.block.frame(pulse))
            .unwrap_or(Frame::FIRST);
        output.set_clip_start(ClipStart::new(frame, launch.time.exact_position()));
        self.send_segments(context, &playing, (tick, time), Search::New, output);
    }

    /// Finds the movements that `search` asks for, and sends those that the engine
    /// does not make yet.
    fn send_segments(
        &mut self,
        context: &Context<'_>,
        playing: &Playing,
        (tick, time): (TickIndex, TickTime),
        search: Search,
        output: &mut TrackOutput,
    ) {
        let has_new_tempo = tick == TickIndex::FIRST && context.refresh.has_new_tempo;
        let has_ended = |span: &Option<LaneSpan>| span.is_some_and(|span| span.has_ended(time));
        if search == Search::Ended && !has_new_tempo && !self.spans.iter().any(has_ended) {
            return;
        }
        let clip = context.clip(playing.clip);
        let place = playing.place(time);
        for (index, entry) in LaneIndex::all().zip(&mut self.spans) {
            let old = *entry;
            if search != Search::Ended || has_ended(&old) {
                *entry = context.span(clip, index, &place);
            }
            let is_sent = match search {
                Search::New => context.lane(clip, index).is_some(),
                Search::All | Search::Ended => *entry != old || (has_new_tempo && old.is_some()),
            };
            if is_sent {
                let segment = entry.map(|span| span.segment(time));
                output.push_segment(LaneSegment::new(tick, index, segment));
            }
        }
    }

    fn clear_lanes(&mut self, context: &Context<'_>, tick: TickIndex, output: &mut TrackOutput) {
        let spans = core::mem::replace(&mut self.spans, [None; LANES]);
        for (index, span) in LaneIndex::all().zip(spans) {
            if span.is_some() || context.patch.lane(index).is_some() {
                output.push_segment(LaneSegment::new(tick, index, None));
            }
        }
    }
}

/// Sorts the notes of a step by their stored pitch, so that the order in which the user
/// added them has no effect on the voices.
fn by_pitch(notes: impl Iterator<Item = Note>) -> [Option<Note>; STEP_NOTES] {
    let mut sorted = [None; STEP_NOTES];
    for note in notes {
        let mut next = Some(note);
        for place in &mut sorted {
            let key = |note: Note| note.pitch().to_byte();
            if next.is_some_and(|next| place.is_none_or(|other| key(next) < key(other))) {
                core::mem::swap(place, &mut next);
            }
        }
    }
    sorted
}

/// The lanes whose movement a tick looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Search {
    /// Those whose movement has ended.
    Ended,
    /// All of them, because an edit or the swing may have changed them.
    All,
    /// All of them, and the engine needs each one, because it knows none.
    New,
}

impl<'a> Context<'a> {
    fn clip(&self, clip: ClipIndex) -> ClipView<'a> {
        self.song.clip(ClipId::new(self.track, clip))
    }

    /// Finds the movement of a lane, if automation can move its parameter.
    fn span(&self, clip: ClipView<'_>, index: LaneIndex, place: &PlaceInClip) -> Option<LaneSpan> {
        let lane = clip.lane(index)?;
        let descriptor = self.patch.descriptor(lane.settings().parameter())?;
        let span = (descriptor.access() != Access::Fixed).then(|| lane.span_at(place))??;
        Some(match descriptor.curve() {
            Curve::Choices(_) => span.held(),
            _ => span,
        })
    }

    /// Returns a lane of a clip, if automation can move its parameter.
    fn lane(&self, clip: ClipView<'_>, index: LaneIndex) -> Option<Lane> {
        let parameter = clip.lane(index)?.settings().parameter();
        let descriptor = self.patch.descriptor(parameter)?;
        (descriptor.access() != Access::Fixed).then_some(Lane::new(parameter))
    }

    /// Sends the lanes of a clip if the patch has others or gets others earlier in
    /// the block, and returns whether it did.
    fn update_lanes(&self, clip: ClipView<'_>, tick: TickIndex, output: &mut TrackOutput) -> bool {
        let mut lanes = [None; LANES];
        for (index, lane) in LaneIndex::all().zip(&mut lanes) {
            *lane = self.lane(clip, index);
        }
        let is_other = output.has_lanes()
            || LaneIndex::all()
                .zip(lanes)
                .any(|(index, lane)| self.patch.lane(index) != lane);
        if is_other {
            output.push_lanes(tick, lanes);
        }
        is_other
    }
}
