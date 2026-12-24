use vave_mod::{Access, Curve, LANES, Lane, LaneIndex, Patch};

use crate::{
    BlockTime, ClipId, ClipIndex, ClipStart, ClipView, FineOffset, Frame, Key, LaneSegment,
    LaneSpan, Launch, LiveNote, Mode, NoteId, NoteStart, SceneIndex, Song, SongTime, Swing,
    TickIndex, TickTime, TrackIndex,
    effects::{Scale, StepEffects},
    output::TrackOutput,
    playing::{Fill, Playing},
    reading::Reader,
    repeats::Repeating,
    sounding::{SoundingNotes, Until},
    span::PlaceInClip,
};

/// The state of a track.
#[derive(Clone, Debug)]
pub(crate) struct Track {
    pub(crate) notes: SoundingNotes,
    pub(crate) playing: Option<Playing>,
    /// The place of the notes in the clip that plays.
    reader: Reader,
    pub(crate) waiting: Option<Waiting>,
    /// The scene whose launch took effect last, unless the track got a later one
    /// by itself.
    pub(crate) scene: Option<SceneIndex>,
    /// The note effects at the last step that began.
    now: StepEffects,
    /// The note effects for notes of another step, which play early or late.
    apart: StepEffects,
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
        Some(Playing::new(
            clip,
            self.time,
            settings,
            context.shared.swing,
        ))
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
    pub(crate) shared: &'a Shared<'a>,
    pub(crate) patch: &'a Patch,
    pub(crate) track: TrackIndex,
}

/// What all tracks read while they compute a block.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shared<'a> {
    pub(crate) song: &'a Song,
    pub(crate) block: BlockTime,
    /// The time of the pulse 0 of the block.
    pub(crate) start: SongTime,
    pub(crate) swing: Swing,
    pub(crate) mode: (Key, Mode),
    /// The key and the mode that wait for their time.
    pub(crate) waiting_mode: Option<WaitingMode>,
    pub(crate) fill: Fill,
    pub(crate) refresh: LaneRefresh,
    pub(crate) is_running: bool,
}

impl Shared<'_> {
    /// Returns the key and the mode for the notes of a step that begins at `time`,
    /// which may play before it.
    fn mode_at(&self, time: SongTime) -> (Key, Mode) {
        self.waiting_mode
            .filter(|waiting| time.pulses_since(waiting.time) >= 0)
            .map_or(self.mode, |waiting| waiting.mode)
    }
}

/// The key and the mode of a scene that wait for their time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WaitingMode {
    pub(crate) time: SongTime,
    pub(crate) mode: (Key, Mode),
    pub(crate) scene: SceneIndex,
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
            reader: Reader::IDLE,
            waiting: None,
            scene: None,
            now: StepEffects::NONE,
            apart: StepEffects::NONE,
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
        Scale::new(patch, self.now.automation(), project)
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
        if is_first {
            self.now.begin_block();
            self.apart.begin_block();
        }
        let is_lost = core::mem::take(&mut self.has_lost_lanes);
        let is_at = |launch: &Waiting, pulse: SongTime| pulse.pulses_since(launch.time) >= 0;
        let end_of_block = context.shared.start.plus(context.shared.block.last_pulse());
        let launch = self
            .waiting
            .filter(|launch| context.shared.is_running && is_at(launch, end_of_block));
        let launch_now = launch.filter(|launch| is_at(launch, time.last_pulse()));

        if is_first && context.shared.refresh.is_cleared && launch_now.is_none() {
            self.now = StepEffects::NONE;
            self.clear_lanes(context, tick, output);
        }
        if !context.shared.is_running {
            return;
        }
        let is_moved = is_first
            && self.playing.as_mut().is_some_and(|playing| {
                let clip = context.clip(playing.clip);
                let is_moved = playing.update(clip.settings(), context.shared.swing, first_pulse);
                self.reader.update(playing, clip, first_pulse);
                is_moved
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
            self.now.read(context.patch, clip, playing.current_step());
        }
        self.send_segments(context, &playing, (tick, time), search, output);
    }

    /// Plays what lies at a pulse: a launch, the ends and repeats of notes, a step,
    /// and new notes.
    pub(crate) fn play_pulse(
        &mut self,
        context: &Context<'_>,
        pulse: Pulse,
        output: &mut TrackOutput,
    ) {
        self.notes.advance_to(pulse.frame, output);
        let launch = self.waiting.take_if(|launch| {
            context.shared.is_running && pulse.time.pulses_since(launch.time) >= 0
        });
        if let Some(launch) = launch {
            self.notes.end_sequenced(pulse.frame, output);
            self.playing = launch.playing(context);
            self.scene = launch.scene;
            self.now = StepEffects::NONE;
            self.apart = StepEffects::NONE;
            if let Some(playing) = &self.playing {
                let clip = context.clip(playing.clip);
                self.reader.start(playing, clip);
                self.now.read(context.patch, clip, playing.current_step());
            }
        }
        self.notes.end_due(pulse.count, pulse.frame, output);
        let Some(playing) = self.playing.as_mut().filter(|_| context.shared.is_running) else {
            return;
        };
        let clip = ClipId::new(context.track, playing.clip);
        if let Some(step) = playing.take_step(pulse.time) {
            let clip = context.shared.song.clip(clip);
            self.now.read(context.patch, clip, step.number);
        }
        self.play_notes(context, clip, pulse, output);
    }

    /// Starts a note that the user plays.
    pub(crate) fn play_live(
        &mut self,
        context: &Context<'_>,
        note: LiveNote,
        (frame, count): (Frame, u32),
        output: &mut TrackOutput,
    ) {
        let effects = self.now.effects(context.patch, context.shared.mode);
        let Some(number) = effects.note(note.pitch()) else {
            return;
        };
        let pitch = effects.pitch(context.shared.song, number, FineOffset::ZERO);
        let start =
            NoteStart::new(frame, NoteId::new(0), number, pitch, count).with_level(note.level());
        let until = Until::Release(note.source());
        let _id = self.notes.start(until, start, output);
    }

    /// Starts the notes of the clip that are due at a pulse.
    ///
    /// The last notes of a step and the first ones of the next step can share a
    /// pulse, because swing moves times closer together. Steps that a change has
    /// made late play one per pulse.
    fn play_notes(
        &mut self,
        context: &Context<'_>,
        clip: ClipId,
        pulse: Pulse,
        output: &mut TrackOutput,
    ) {
        if !self.reader.is_due(pulse.time) {
            return;
        }
        let is_on_time = self.reader.is_on_time(pulse.time);
        self.play_step(context, clip, pulse, output);
        if is_on_time && self.reader.is_on_time(pulse.time) {
            self.play_step(context, clip, pulse, output);
        }
    }

    fn play_step(
        &mut self,
        context: &Context<'_>,
        id: ClipId,
        pulse: Pulse,
        output: &mut TrackOutput,
    ) {
        let clip = context.shared.song.clip(id);
        let launch = self.waiting.map(|launch| launch.time);
        let Some(step) = self.reader.due_step(clip, pulse.time, launch) else {
            return;
        };
        let effects = if self.now.is_of(step.number) {
            &mut self.now
        } else {
            if !self.apart.is_of(step.number) {
                self.apart.read(context.patch, clip, step.number);
            }
            &mut self.apart
        };
        let mode = context.shared.mode_at(self.reader.step_time());
        let effects = effects.effects(context.patch, mode);
        let seed = context.shared.song.seed();
        while let Some((note, time)) = self.reader.take(pulse.time) {
            if !step.plays(note, id, seed, context.shared.fill) {
                continue;
            }
            let Some(number) = effects.note(note.pitch()) else {
                continue;
            };
            let pitch = effects.pitch(context.shared.song, number, note.fine_offset());
            let count = step.note_count(note, id);
            let start = NoteStart::new(pulse.frame, NoteId::new(0), number, pitch, count)
                .with_level(note.level())
                .with_pan(note.pan())
                .with_engine_value(note.engine_value());
            if note.repeats().count() > 1 {
                let repeating = Repeating::new(start, note.repeats(), (pulse.count, time));
                self.notes.start_repeating(start, repeating, output);
            } else {
                let until = Until::Pulse(pulse.count.wrapping_add(time.duration()));
                let _id = self.notes.start(until, start, output);
            }
        }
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
        let pulse = launch.time.pulses_since(context.shared.start);
        let frame = u32::try_from(pulse)
            .ok()
            .and_then(|pulse| context.shared.block.frame(pulse))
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
        let has_new_tempo = tick == TickIndex::FIRST && context.shared.refresh.has_new_tempo;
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
        self.shared.song.clip(ClipId::new(self.track, clip))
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
