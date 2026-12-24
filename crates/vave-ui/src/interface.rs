//! The state of the screens, and what each control does on them.

use vave_seq::{
    CLIP_STEPS, CLIPS, ClipId, ClipIndex, ClipStep, Command, Edit, EditError, Launch, Level,
    NoteNumber, Pitch, SceneIndex, TRACKS, TrackIndex,
};

use crate::{
    Button, Control, Event, Key, Knob, Lights, MixerRow, Send, Session, Time, TrackKind,
    canvas::Canvas,
    control::Place,
    draw,
    notes::{self, NotePlace, PAGE_STEPS, PAGES, ValuePage},
};

/// A press shorter than this many milliseconds is a tap.
const TAP_MILLIS: u32 = 350;
/// After a tap on a note that began at an earlier step, a second tap can follow for
/// this many milliseconds. Only then does the note disappear.
const DOUBLE_TAP_MILLIS: u32 = 250;

/// The number of rows, one for each semitone, that the step editor of a melody
/// shows.
pub(crate) const MELODY_ROWS: u8 = 14;

/// A screen of the device.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Screen {
    /// The four tracks with their clips.
    Overview,
    /// The mixer.
    Mixer,
    /// The place of the performance effects, which do not exist yet.
    Effects,
    /// The place of the macros, which do not exist yet.
    Macros,
    /// The first of two places without a use yet.
    FirstFree,
    /// The second of two places without a use yet.
    SecondFree,
    /// The instrument of the selected track.
    Track,
    /// The step editor of a clip.
    Steps,
}

impl Screen {
    /// The screens for performing, in the order of their black keys.
    const PERFORMING: [Self; 6] = [
        Self::Overview,
        Self::Mixer,
        Self::Effects,
        Self::Macros,
        Self::FirstFree,
        Self::SecondFree,
    ];

    fn is_for_performing(self) -> bool {
        Self::PERFORMING.contains(&self)
    }
}

/// What a key does while it is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Nothing,
    /// The key plays its track.
    Sound(TrackIndex),
    /// The key has launched a clip.
    Clip(ClipId, Undo),
    Fill,
    Throw(TrackIndex, Send),
    /// The key means a note of a step editor.
    Note(HeldNote),
}

/// How to take back the launch of a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Undo {
    /// The clip was empty, so nothing was launched.
    Nothing,
    /// The launch waits in place of an earlier one.
    Cancel(Option<ClipIndex>),
    /// The launch also started playback.
    Stop,
}

/// A note whose key is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HeldNote {
    place: NotePlace,
    /// The selected step when the key went down.
    selected: ClipStep,
    origin: Origin,
    is_changed: bool,
}

/// Where a held note comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    /// The press entered the note.
    New,
    /// The note existed before the press.
    Old,
    /// The press is the second one of a double tap.
    SecondTap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hold {
    action: Action,
    /// The screen on which the key went down.
    screen: Screen,
    since: Time,
}

/// A screen that shows only while its key is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Peek {
    key: Key,
    since: Time,
    back: (Screen, TrackIndex, ClipIndex),
}

/// A note that disappears unless a second tap follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TappedNote {
    place: NotePlace,
    since: Time,
}

/// The present screen, and what the user selected and holds.
///
/// The caller passes every event with its time to [`handle`](Self::handle), and
/// calls [`advance`](Self::advance) between them, because some taps take effect
/// later.
///
/// # Examples
///
/// ```
/// use vave_ui::{Button, Control, Event, Interface, Knob, Screen, Session, Time};
///
/// let (mut interface, mut session) = (Interface::new(), Session::new());
/// let time = Time::from_millis(0);
/// interface.handle(Event::Turn(Knob::Select, 2), &mut session, time);
/// let edit = Control::Button(Button::Edit);
/// interface.handle(Event::Press(edit), &mut session, time);
/// assert_eq!(interface.screen(), Screen::Track);
/// ```
#[derive(Clone, Debug)]
pub struct Interface {
    screen: Screen,
    peek: Option<Peek>,
    track: TrackIndex,
    /// The clip of each track that was launched or opened last.
    clips: [ClipIndex; TRACKS],
    mixer_row: MixerRow,
    /// The selected sound of each track.
    sounds: [u8; TRACKS],
    octaves: [i8; TRACKS],
    page: u8,
    /// The selected step of a melody.
    step: ClipStep,
    /// The number of the note in the top row of a melody.
    top: u8,
    value_page: ValuePage,
    holds: [Option<Hold>; Key::COUNT as usize],
    tapped: Option<TappedNote>,
    /// Whether HOME is down and has not done anything yet.
    home: Home,
    /// The last edit that the song refused, for a caller that reports it.
    refusal: Option<EditError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Home {
    Up,
    Down,
    /// Another control used it, so its release does nothing.
    Used,
}

impl Default for Interface {
    fn default() -> Self {
        Self::new()
    }
}

impl Interface {
    /// Creates an interface that shows the overview.
    #[expect(
        clippy::missing_panics_doc,
        clippy::expect_used,
        reason = "the first track and the first clip always exist"
    )]
    #[must_use]
    pub fn new() -> Self {
        let clip = ClipIndex::new(0).expect("a track has a first clip");
        Self {
            screen: Screen::Overview,
            peek: None,
            track: TrackIndex::new(0).expect("a song has a first track"),
            clips: [clip; TRACKS],
            mixer_row: MixerRow::Level,
            sounds: [0; TRACKS],
            octaves: [0, 0, -2, 0],
            page: 0,
            step: notes::step(0),
            top: 72,
            value_page: ValuePage::Sound,
            holds: [None; Key::COUNT as usize],
            tapped: None,
            home: Home::Up,
            refusal: None,
        }
    }

    /// Returns the present screen.
    #[must_use]
    pub const fn screen(&self) -> Screen {
        self.screen
    }

    /// Returns why the song refused a change since the last call, if it did.
    pub const fn take_refusal(&mut self) -> Option<EditError> {
        self.refusal.take()
    }

    /// Lets the taps take effect that wait for a second one.
    pub fn advance(&mut self, session: &mut Session, now: Time) {
        let is_over = |tapped: &mut TappedNote| now.millis_since(tapped.since) >= DOUBLE_TAP_MILLIS;
        if let Some(tapped) = self.tapped.take_if(is_over) {
            self.note(notes::remove(session, tapped.place));
        }
    }

    /// Applies an event, which happened at `now`.
    pub fn handle(&mut self, event: Event, session: &mut Session, now: Time) {
        self.advance(session, now);
        match event {
            Event::Press(Control::Key(key)) => self.press_key(key, session, now),
            Event::Release(Control::Key(key)) => self.release_key(key, session, now),
            Event::Press(Control::Button(button)) => self.press_button(button, session),
            Event::Release(Control::Button(Button::Home)) => {
                if core::mem::replace(&mut self.home, Home::Up) == Home::Down {
                    self.show(Screen::Overview, session);
                }
            }
            Event::Release(Control::Button(_)) => {}
            Event::Turn(knob, detents) => self.turn(knob, detents, session),
        }
    }

    /// Draws the part of the present screen that lies on the canvas.
    pub fn draw(&self, canvas: &mut Canvas<'_>, session: &Session, now: Time) {
        draw::screen(canvas, self, session, now);
    }

    pub(crate) const fn track(&self) -> TrackIndex {
        self.track
    }

    pub(crate) fn clip(&self) -> ClipId {
        ClipId::new(self.track, self.clip_of(self.track))
    }

    pub(crate) const fn mixer_row(&self) -> MixerRow {
        self.mixer_row
    }

    pub(crate) const fn page(&self) -> u8 {
        self.page
    }

    pub(crate) const fn step(&self) -> ClipStep {
        self.step
    }

    pub(crate) const fn top(&self) -> u8 {
        self.top
    }

    pub(crate) const fn value_page(&self) -> ValuePage {
        self.value_page
    }

    /// Returns the selected sound of the selected track.
    pub(crate) fn sound(&self) -> u8 {
        let sound = self.sounds.get(usize::from(self.track.number()));
        sound.copied().unwrap_or_default()
    }

    /// Returns the notes of the present screen whose keys are down.
    pub(crate) fn held_notes(&self) -> impl Iterator<Item = NotePlace> {
        self.present_holds().filter_map(|hold| match hold.action {
            Action::Note(note) => Some(note.place),
            Action::Nothing
            | Action::Sound(_)
            | Action::Clip(..)
            | Action::Fill
            | Action::Throw(..) => None,
        })
    }

    /// Returns the numbers of the lowest and the highest note that the keys play.
    pub(crate) fn key_range(&self) -> (u8, u8) {
        let lowest = self.lowest_note();
        (lowest, lowest + Key::COUNT - 1)
    }

    /// Returns the lights that are on.
    #[must_use]
    pub fn lights(&self, session: &Session, now: Time) -> Lights {
        let mut lights = Lights::default();
        for key in Key::all() {
            if self.is_lit(key, session, now) {
                lights.switch_on(Control::Key(key));
            }
        }
        if session.is_running() {
            lights.switch_on(Control::Button(Button::Play));
        }
        let (is_down_lit, is_up_lit) = match (self.screen, Session::kind(self.track)) {
            (Screen::Steps, TrackKind::Drums | TrackKind::Sampler) => {
                (self.page > 0, self.page + 1 < PAGES)
            }
            (Screen::Steps | Screen::Track, TrackKind::Synthesizer) => {
                let octave = self.octave();
                (octave < 0, octave > 0)
            }
            (Screen::Track, TrackKind::Drums | TrackKind::Sampler)
            | (
                Screen::Overview
                | Screen::Mixer
                | Screen::Effects
                | Screen::Macros
                | Screen::FirstFree
                | Screen::SecondFree,
                _,
            ) => (false, false),
        };
        for (is_lit, button) in [
            (is_down_lit, Button::OctaveDown),
            (is_up_lit, Button::OctaveUp),
        ] {
            if is_lit {
                lights.switch_on(Control::Button(button));
            }
        }
        lights
    }

    fn is_lit(&self, key: Key, session: &Session, now: Time) -> bool {
        let is_down = self.hold(key).is_some();
        match (key.place(), self.screen) {
            (Place::Black(number), screen) if screen.is_for_performing() => {
                let screen_of_key = Screen::PERFORMING.get(usize::from(number));
                screen_of_key.map_or_else(
                    || is_down || is_scene_lit(number - 6, session, now),
                    |screen| *screen == self.screen,
                )
            }
            (Place::White(number), Screen::Overview) => {
                clip_of_key(number).is_some_and(|clip| match session.waiting(clip.track()) {
                    Some(waiting) if waiting == clip.clip() => now.is_blink_on(),
                    _ => plays(session, clip),
                })
            }
            (Place::White(number), Screen::Mixer) => {
                let Ok(track) = TrackIndex::new(number / 4) else {
                    return false;
                };
                let strip = session.mixer().strip(track);
                match number % 4 {
                    0 => strip.is_muted,
                    1 => strip.is_solo,
                    2 => strip.throws[Send::Delay as usize],
                    _ => strip.throws[Send::Reverb as usize],
                }
            }
            (place, Screen::Steps) => match (Session::kind(self.track), place) {
                (TrackKind::Synthesizer, _) => {
                    let number = self.number_of(key);
                    let place = number.map(|number| self.place(self.step, number));
                    is_down || place.is_some_and(|place| notes::sounding(session, place).is_some())
                }
                (_, Place::White(number)) => {
                    let step = notes::step(self.page * PAGE_STEPS + number);
                    let is_set = NoteNumber::new(self.sound())
                        .is_ok_and(|sound| notes::get(session, self.place(step, sound)).is_some());
                    let position = session.position(self.clip());
                    let is_played = position.is_some_and(|position| position.step() == step);
                    is_set != is_played
                }
                (_, Place::Black(_)) => false,
            },
            (
                _,
                Screen::Overview
                | Screen::Mixer
                | Screen::Effects
                | Screen::Macros
                | Screen::FirstFree
                | Screen::SecondFree
                | Screen::Track,
            ) => is_down,
        }
    }

    fn press_key(&mut self, key: Key, session: &mut Session, now: Time) {
        let place = key.place();
        let is_home_down = self.home != Home::Up;
        if let Place::Black(number) = place
            && (self.screen.is_for_performing() || is_home_down)
        {
            if let Some(screen) = Screen::PERFORMING.get(usize::from(number)) {
                self.use_home();
                self.peek_at(key, *screen, session, now);
            } else if self.screen.is_for_performing() {
                let action = self.press_performance_key(number - 6, session);
                self.hold_key(key, action, now);
            }
            return;
        }
        let action = match (place, self.screen) {
            (Place::White(number), Screen::Overview) => {
                clip_of_key(number).map_or(Action::Nothing, |clip| self.launch(clip, session))
            }
            (Place::White(number), Screen::Mixer) => press_mixer_key(number, session),
            (_, Screen::Track) => self.press_instrument_key(key, session),
            (_, Screen::Steps) => match (Session::kind(self.track), place) {
                (TrackKind::Synthesizer, _) => self.press_melody_key(key, session),
                (_, Place::White(number)) => self.press_step_key(key, number, session),
                (_, Place::Black(_)) => {
                    self.keep_held_notes();
                    Action::Nothing
                }
            },
            (
                _,
                Screen::Overview
                | Screen::Mixer
                | Screen::Effects
                | Screen::Macros
                | Screen::FirstFree
                | Screen::SecondFree,
            ) => Action::Nothing,
        };
        self.hold_key(key, action, now);
    }

    fn hold_key(&mut self, key: Key, action: Action, now: Time) {
        let screen = self.screen;
        if let Some(hold) = self.holds.get_mut(usize::from(key.number())) {
            *hold = Some(Hold {
                action,
                screen,
                since: now,
            });
        }
    }

    fn release_key(&mut self, key: Key, session: &mut Session, now: Time) {
        if let Some(peek) = self.peek.take_if(|peek| peek.key == key) {
            if now.millis_since(peek.since) >= TAP_MILLIS {
                let clip;
                (self.screen, self.track, clip) = peek.back;
                if self.screen == Screen::Steps {
                    self.remember(ClipId::new(self.track, clip));
                }
            }
            return;
        }
        let hold = self.holds.get_mut(usize::from(key.number()));
        let Some(hold) = hold.and_then(Option::take) else {
            return;
        };
        match hold.action {
            Action::Nothing | Action::Clip(..) => {}
            Action::Sound(track) => session.end(track, key),
            Action::Fill => session.command(Command::ReleaseFill),
            Action::Throw(track, send) => set_throw(session, track, send, false),
            Action::Note(note) => {
                session.end(note.place.clip.track(), key);
                let is_short = now.millis_since(hold.since) < TAP_MILLIS;
                let is_tap = is_short && hold.screen == self.screen;
                self.release_note(note, is_tap, session, now);
            }
        }
    }

    fn release_note(&mut self, note: HeldNote, is_tap: bool, session: &mut Session, now: Time) {
        let result = if note.is_changed {
            notes::remove_covered(session, note.place)
        } else if note.origin == Origin::New || !is_tap {
            Ok(())
        } else if note.place.step == note.selected {
            notes::remove(session, note.place)
        } else if note.origin == Origin::SecondTap {
            let pitch = Pitch::Note(note.place.number);
            session.edit(&Edit::Split(note.place.clip, note.selected, pitch))
        } else {
            self.tapped = Some(TappedNote {
                place: note.place,
                since: now,
            });
            Ok(())
        };
        self.note(result);
    }

    fn press_button(&mut self, button: Button, session: &mut Session) {
        self.keep_held_notes();
        match button {
            Button::Home => self.home = Home::Down,
            Button::Edit => self.press_edit(session),
            Button::Seq => {
                let screen = match self.screen {
                    Screen::Steps => Screen::Track,
                    Screen::Overview
                    | Screen::Mixer
                    | Screen::Effects
                    | Screen::Macros
                    | Screen::FirstFree
                    | Screen::SecondFree
                    | Screen::Track => Screen::Steps,
                };
                if screen == Screen::Steps {
                    self.open_steps(self.clip(), session);
                } else {
                    self.show(screen, session);
                }
            }
            Button::Play => {
                if session.is_running() {
                    session.command(Command::Stop);
                } else {
                    self.start(session);
                }
            }
            Button::OctaveDown => self.press_octave(-1, session),
            Button::OctaveUp => self.press_octave(1, session),
            Button::Fx
            | Button::Sel
            | Button::Env
            | Button::Lfo
            | Button::Glo
            | Button::Save
            | Button::Arp
            | Button::Rec => {}
        }
    }

    /// Opens the editor of the thing that is held, or goes up a level.
    fn press_edit(&mut self, session: &mut Session) {
        if self.home != Home::Up {
            self.use_home();
            return;
        }
        let clip = self.present_holds().find_map(|hold| match hold.action {
            Action::Clip(clip, undo) => Some((clip, undo)),
            Action::Nothing
            | Action::Sound(_)
            | Action::Fill
            | Action::Throw(..)
            | Action::Note(_) => None,
        });
        if let Some((clip, undo)) = clip {
            match undo {
                Undo::Nothing => {}
                Undo::Cancel(before) => {
                    if session.waiting(clip.track()) == Some(clip.clip()) {
                        session.command(Command::CancelLaunch(clip.track()));
                        if let Some(before) = before {
                            let launch = Launch::Start(before);
                            session.command(Command::Launch(clip.track(), launch));
                        }
                    }
                }
                Undo::Stop => session.command(Command::Stop),
            }
            self.open_steps(clip, session);
            return;
        }
        let is_alone = self
            .present_holds()
            .all(|hold| matches!(hold.action, Action::Nothing | Action::Fill));
        if is_alone {
            let screen = match self.screen {
                Screen::Overview => Screen::Track,
                Screen::Mixer
                | Screen::Effects
                | Screen::Macros
                | Screen::FirstFree
                | Screen::SecondFree
                | Screen::Track
                | Screen::Steps => Screen::Overview,
            };
            self.show(screen, session);
        }
    }

    fn press_octave(&mut self, direction: i8, session: &mut Session) {
        match (self.screen, Session::kind(self.track)) {
            (Screen::Steps, TrackKind::Drums | TrackKind::Sampler) => {
                let page = self.page.saturating_add_signed(direction).min(PAGES - 1);
                if page != self.page {
                    self.let_go_of_notes(session);
                    self.page = page;
                }
            }
            (Screen::Steps | Screen::Track, TrackKind::Synthesizer) => {
                self.finish_tap(session);
                let track = usize::from(self.track.number());
                if let Some(octave) = self.octaves.get_mut(track) {
                    let moved = (*octave + direction).clamp(-3, 3);
                    if moved != *octave {
                        *octave = moved;
                        self.scroll(12 * direction);
                    }
                }
            }
            (Screen::Track, TrackKind::Drums | TrackKind::Sampler)
            | (
                Screen::Overview
                | Screen::Mixer
                | Screen::Effects
                | Screen::Macros
                | Screen::FirstFree
                | Screen::SecondFree,
                _,
            ) => {}
        }
    }

    fn turn(&mut self, knob: Knob, detents: i8, session: &mut Session) {
        self.keep_held_notes();
        let number = match knob {
            Knob::Select => return self.turn_select(detents, session),
            Knob::Presets => {
                if self.held_notes().next().is_some() {
                    self.value_page = if detents > 0 {
                        ValuePage::Rhythm
                    } else {
                        ValuePage::Sound
                    };
                }
                return;
            }
            Knob::Algorithm => {
                if self.shows_melody() {
                    self.scroll(detents);
                }
                return;
            }
            Knob::One => 0,
            Knob::Two => 1,
            Knob::Three => 2,
            Knob::Four => 3,
        };
        match self.screen {
            Screen::Overview => change_strip(number, MixerRow::Level, detents, session),
            Screen::Mixer => change_strip(number, self.mixer_row, detents, session),
            Screen::Steps => self.change_notes(number, detents, session),
            Screen::Effects
            | Screen::Macros
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::Track => {}
        }
    }

    /// Lets the release of a held note no longer count as a tap, which could remove or
    /// split the note.
    fn keep_held_notes(&mut self) {
        for hold in self.holds.iter_mut().flatten() {
            if let Action::Note(note) = &mut hold.action {
                note.is_changed = true;
            }
        }
    }

    /// Ends the hold of every note, whose key then only sounds until it goes up.
    ///
    /// An editor that opens or moves to another page no longer shows the held notes, so
    /// a turn must not change them.
    fn let_go_of_notes(&mut self, session: &mut Session) {
        let mut result = Ok(());
        for hold in self.holds.iter_mut().flatten() {
            if let Action::Note(note) = hold.action {
                if note.is_changed {
                    result = result.and(notes::remove_covered(session, note.place));
                }
                hold.action = Action::Sound(note.place.clip.track());
            }
        }
        self.note(result);
    }

    fn turn_select(&mut self, detents: i8, session: &mut Session) {
        match (self.screen, Session::kind(self.track)) {
            (Screen::Overview, _) => {
                let track = moved(self.track.number(), detents, TRACKS);
                self.track = TrackIndex::new(track).unwrap_or(self.track);
            }
            (Screen::Mixer, _) => {
                let row = moved(self.mixer_row as u8, detents, MixerRow::ALL.len());
                let row = MixerRow::ALL.get(usize::from(row));
                self.mixer_row = row.copied().unwrap_or_default();
            }
            (Screen::Steps, TrackKind::Synthesizer) => self.turn_step(detents, session),
            (Screen::Steps, kind @ (TrackKind::Drums | TrackKind::Sampler)) => {
                if self.held_notes().next().is_none() {
                    let sound = moved(self.sound(), detents, kind.sounds().into());
                    self.select_sound(sound);
                }
            }
            (
                Screen::Effects
                | Screen::Macros
                | Screen::FirstFree
                | Screen::SecondFree
                | Screen::Track,
                _,
            ) => {}
        }
    }

    /// Moves the selected step of a melody, and the ends of the held notes with it.
    fn turn_step(&mut self, detents: i8, session: &mut Session) {
        self.finish_tap(session);
        let earliest = self.held_notes().map(|note| note.step).max();
        let step = notes::step(moved(self.step.number(), detents, CLIP_STEPS));
        let step = earliest.map_or(step, |earliest| step.max(earliest));
        if step == self.step {
            return;
        }
        let difference = i16::from(step.number()) - i16::from(self.step.number());
        self.step = step;
        self.page = step.number() / PAGE_STEPS;
        let mut result = Ok(());
        for hold in self.holds.iter().flatten() {
            if let Action::Note(note) = hold.action {
                result = result.and(notes::stretch(session, note.place, difference));
            }
        }
        self.note(result);
        self.show_selected_notes(session);
    }

    /// Changes a value of each held note.
    fn change_notes(&mut self, knob: u8, detents: i8, session: &mut Session) {
        let page = self.value_page;
        let mut result = Ok(());
        for hold in self.holds.iter().flatten() {
            if let Action::Note(held) = hold.action
                && let Some(note) = notes::get(session, held.place)
            {
                let note = notes::turned(note, page, knob, detents);
                result = result.and(notes::put(session, held.place.clip, note));
            }
        }
        self.note(result);
        if self.shows_melody() && self.held_notes().next().is_some() {
            self.show_selected_notes(session);
        }
    }

    fn launch(&mut self, clip: ClipId, session: &mut Session) -> Action {
        if !session.has_notes(clip) {
            return Action::Clip(clip, Undo::Nothing);
        }
        self.remember(clip);
        let before = session.waiting(clip.track());
        session.command(Command::Launch(clip.track(), Launch::Start(clip.clip())));
        if session.is_running() {
            return Action::Clip(clip, Undo::Cancel(before));
        }
        session.command(Command::Start);
        Action::Clip(clip, Undo::Stop)
    }

    /// Launches the clips of a scene that hold notes. The other tracks play on.
    fn launch_scene(&mut self, scene: SceneIndex, session: &mut Session) {
        for clip in clips_of_scene(scene) {
            if session.has_notes(clip) {
                self.remember(clip);
                session.command(Command::Launch(clip.track(), Launch::Start(clip.clip())));
            }
        }
    }

    fn press_performance_key(&mut self, number: u8, session: &mut Session) -> Action {
        let Ok(scene) = SceneIndex::new(number) else {
            session.command(Command::PressFill);
            return Action::Fill;
        };
        self.launch_scene(scene, session);
        if !session.is_running() {
            session.command(Command::Start);
        }
        Action::Nothing
    }

    /// Starts playback with the clips that played last, or with the first scene. In a
    /// step editor, its clip plays too.
    fn start(&mut self, session: &mut Session) {
        if self.screen == Screen::Steps {
            let clip = self.clip();
            session.command(Command::Launch(clip.track(), Launch::Start(clip.clip())));
        } else if TrackIndex::all().all(|track| session.chosen(track).is_none())
            && let Ok(scene) = SceneIndex::new(0)
        {
            self.launch_scene(scene, session);
        }
        session.command(Command::Start);
    }

    fn press_instrument_key(&mut self, key: Key, session: &mut Session) -> Action {
        let number = match (Session::kind(self.track), key.place()) {
            (TrackKind::Synthesizer, _) => self.number_of(key),
            (kind, Place::White(sound)) if sound < kind.sounds() => {
                self.select_sound(sound);
                NoteNumber::new(sound).ok()
            }
            (TrackKind::Drums | TrackKind::Sampler, Place::White(_) | Place::Black(_)) => None,
        };
        let Some(number) = number else {
            return Action::Nothing;
        };
        session.play(self.track, key, number, Level::FULL);
        Action::Sound(self.track)
    }

    /// Enters a note at a step of the selected sound, or takes hold of the one there.
    fn press_step_key(&mut self, key: Key, number: u8, session: &mut Session) -> Action {
        let step = notes::step(self.page * PAGE_STEPS + number);
        let Some(sound) = NoteNumber::new(self.sound()).ok() else {
            return Action::Nothing;
        };
        let place = self.place(step, sound);
        let origin = if notes::get(session, place).is_some() {
            Origin::Old
        } else {
            let result = notes::add(session, place);
            self.note(result);
            if result.is_err() {
                return Action::Nothing;
            }
            Origin::New
        };
        if !session.is_running() {
            session.play(self.track, key, sound, Level::FULL);
        }
        Action::Note(HeldNote {
            place,
            selected: step,
            origin,
            is_changed: false,
        })
    }

    /// Enters a note at the selected step, or takes hold of the one that sounds there.
    fn press_melody_key(&mut self, key: Key, session: &mut Session) -> Action {
        let Some(number) = self.number_of(key) else {
            return Action::Nothing;
        };
        let here = self.place(self.step, number);
        let is_same = |tapped: &mut TappedNote| {
            tapped.place.number == number && tapped.place.clip == here.clip
        };
        let first_tap = self.tapped.take_if(is_same);
        self.finish_tap(session);
        self.show_note(number.number());
        session.play(self.track, key, number, Level::FULL);
        let (place, origin) = if let Some(note) = notes::sounding(session, here) {
            let place = NotePlace {
                step: note.step(),
                ..here
            };
            if self.held_notes().any(|held| held == place) {
                return Action::Sound(self.track);
            }
            let origin = first_tap.map_or(Origin::Old, |_| Origin::SecondTap);
            (place, origin)
        } else {
            let result = notes::add(session, here);
            self.note(result);
            if result.is_err() {
                return Action::Sound(self.track);
            }
            (here, Origin::New)
        };
        Action::Note(HeldNote {
            place,
            selected: self.step,
            origin,
            is_changed: false,
        })
    }

    fn peek_at(&mut self, key: Key, screen: Screen, session: &mut Session, now: Time) {
        self.finish_tap(session);
        let present = (self.screen, self.track, self.clip_of(self.track));
        let back = self.peek.map_or(present, |peek| peek.back);
        self.peek = Some(Peek {
            key,
            since: now,
            back,
        });
        self.screen = screen;
    }

    fn show(&mut self, screen: Screen, session: &mut Session) {
        self.finish_tap(session);
        self.peek = None;
        self.screen = screen;
    }

    fn open_steps(&mut self, clip: ClipId, session: &mut Session) {
        self.show(Screen::Steps, session);
        self.let_go_of_notes(session);
        self.track = clip.track();
        self.remember(clip);
        self.page = 0;
        self.step = notes::step(0);
        self.value_page = ValuePage::Sound;
        let numbers = session.clip(clip).notes().filter_map(notes::number);
        let highest = numbers.map(NoteNumber::number).max();
        let highest = highest.unwrap_or_else(|| self.lowest_note() + 12);
        self.top = (highest + 2).clamp(MELODY_ROWS, 127);
    }

    /// Removes the note that still waits for a second tap.
    fn finish_tap(&mut self, session: &mut Session) {
        if let Some(tapped) = self.tapped.take() {
            self.note(notes::remove(session, tapped.place));
        }
    }

    const fn note(&mut self, result: Result<(), EditError>) {
        if let Err(error) = result {
            self.refusal = Some(error);
        }
    }

    const fn use_home(&mut self) {
        if matches!(self.home, Home::Down) {
            self.home = Home::Used;
        }
    }

    fn remember(&mut self, clip: ClipId) {
        if let Some(entry) = self.clips.get_mut(usize::from(clip.track().number())) {
            *entry = clip.clip();
        }
    }

    fn clip_of(&self, track: TrackIndex) -> ClipIndex {
        let clip = self.clips.get(usize::from(track.number()));
        *clip.unwrap_or(&self.clips[0])
    }

    fn select_sound(&mut self, sound: u8) {
        if let Some(entry) = self.sounds.get_mut(usize::from(self.track.number())) {
            *entry = sound;
        }
    }

    const fn place(&self, step: ClipStep, number: NoteNumber) -> NotePlace {
        let clip = ClipId::new(self.track, self.clips[self.track.number() as usize]);
        NotePlace { clip, step, number }
    }

    /// Returns the number of the note that a key plays on a synthesizer.
    fn number_of(&self, key: Key) -> Option<NoteNumber> {
        NoteNumber::new(self.lowest_note() + key.number()).ok()
    }

    fn octave(&self) -> i8 {
        let octave = self.octaves.get(usize::from(self.track.number()));
        octave.copied().unwrap_or_default()
    }

    fn lowest_note(&self) -> u8 {
        Key::FIRST_NOTE.saturating_add_signed(12 * self.octave())
    }

    fn hold(&self, key: Key) -> Option<&Hold> {
        self.holds.get(usize::from(key.number()))?.as_ref()
    }

    /// Returns the holds that began on the present screen.
    fn present_holds(&self) -> impl Iterator<Item = &Hold> {
        let holds = self.holds.iter().flatten();
        holds.filter(|hold| hold.screen == self.screen)
    }

    fn shows_melody(&self) -> bool {
        self.screen == Screen::Steps && Session::kind(self.track) == TrackKind::Synthesizer
    }

    fn scroll(&mut self, rows: i8) {
        let top = self.top.saturating_add_signed(rows);
        self.top = top.clamp(MELODY_ROWS - 1, 127);
    }

    /// Scrolls no further than it must to show a note.
    fn show_note(&mut self, number: u8) {
        let lowest_top = number;
        let highest_top = number + MELODY_ROWS - 1;
        self.top = self
            .top
            .clamp(lowest_top, highest_top)
            .clamp(MELODY_ROWS - 1, 127);
    }

    /// Scrolls to the notes on the selected step, if none of them is in view.
    fn show_selected_notes(&mut self, session: &Session) {
        let rows = self.top + 1 - MELODY_ROWS..=self.top;
        let notes = session.clip(self.clip()).notes();
        let mut numbers = notes
            .filter(|note| notes::covers(*note, self.step))
            .filter_map(notes::number)
            .map(NoteNumber::number);
        if let Some(first) = numbers.next()
            && !rows.contains(&first)
            && !numbers.any(|number| rows.contains(&number))
        {
            self.show_note(first);
        }
    }
}

/// Returns a number moved by `detents` within `0..count`.
fn moved(number: u8, detents: i8, count: usize) -> u8 {
    let last = u8::try_from(count.saturating_sub(1)).unwrap_or(u8::MAX);
    number.saturating_add_signed(detents).min(last)
}

fn clip_of_key(number: u8) -> Option<ClipId> {
    let clips = u8::try_from(CLIPS).ok()?;
    let track = TrackIndex::new(number / clips).ok()?;
    Some(ClipId::new(track, ClipIndex::new(number % clips).ok()?))
}

fn clips_of_scene(scene: SceneIndex) -> impl Iterator<Item = ClipId> {
    let clip = ClipIndex::new(scene.number()).ok();
    TrackIndex::all().filter_map(move |track| Some(ClipId::new(track, clip?)))
}

fn plays(session: &Session, clip: ClipId) -> bool {
    session.position(clip).is_some()
}

fn is_scene_lit(number: u8, session: &Session, now: Time) -> bool {
    let Ok(scene) = SceneIndex::new(number) else {
        return false;
    };
    let clips = || clips_of_scene(scene).filter(|clip| session.has_notes(*clip));
    if clips().any(|clip| session.waiting(clip.track()) == Some(clip.clip())) {
        return now.is_blink_on();
    }
    clips().next().is_some() && clips().all(|clip| plays(session, clip))
}

fn press_mixer_key(number: u8, session: &mut Session) -> Action {
    let Ok(track) = TrackIndex::new(number / 4) else {
        return Action::Nothing;
    };
    let Some(strip) = session.mixer_mut().strip_mut(track) else {
        return Action::Nothing;
    };
    let send = match number % 4 {
        0 => {
            strip.is_muted = !strip.is_muted;
            return Action::Nothing;
        }
        1 => {
            strip.is_solo = !strip.is_solo;
            return Action::Nothing;
        }
        2 => Send::Delay,
        _ => Send::Reverb,
    };
    set_throw(session, track, send, true);
    Action::Throw(track, send)
}

fn change_strip(number: u8, row: MixerRow, detents: i8, session: &mut Session) {
    let track = TrackIndex::new(number).ok();
    if let Some(strip) = track.and_then(|track| session.mixer_mut().strip_mut(track)) {
        strip.change(row, 4 * i16::from(detents));
    }
}

fn set_throw(session: &mut Session, track: TrackIndex, send: Send, is_on: bool) {
    if let Some(strip) = session.mixer_mut().strip_mut(track) {
        strip.throws[send as usize] = is_on;
    }
}
