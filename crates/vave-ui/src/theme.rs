//! Every colour of the screens, named for its purpose.
//!
//! The display has 5 or 6 bits for each channel. Dark colours between two others are
//! written out, because a mixed one can round to a visible tint.

use vave_seq::{Balance, Level, TRACKS, TrackIndex};

use crate::canvas::Colour;

/// The empty part of a screen.
pub(crate) const BACKGROUND: Colour = Colour::new(12, 14, 20);
/// A panel that holds other shapes.
pub(crate) const PANEL: Colour = Colour::new(26, 27, 38);
/// A selected panel, a button, and the empty part of a slider.
pub(crate) const RAISED: Colour = Colour::new(41, 46, 66);
/// A panel that is out of use, such as the channel of a silent track.
pub(crate) const QUIET_PANEL: Colour = Colour::new(16, 20, 33);
/// What is selected or active.
pub(crate) const SELECTED: Colour = Colour::new(255, 197, 61);
/// Text, and what plays now.
pub(crate) const TEXT: Colour = Colour::new(237, 238, 240);
/// Text of something that is off.
pub(crate) const QUIET_TEXT: Colour = Colour::new(119, 123, 132);
/// Shapes on top of a bright colour.
pub(crate) const INK: Colour = BACKGROUND;
/// The outline of something empty.
pub(crate) const EMPTY_OUTLINE: Colour = RAISED;
/// A button and the empty part of a slider on a panel that is out of use.
pub(crate) const QUIET_RAISED: Colour = OTHER_STEP;
/// The icon of a screen that has no function yet.
pub(crate) const PLACEHOLDER: Colour = QUIET_TEXT;

/// The white keys at the edge of a melody.
pub(crate) const WHITE_KEY: Colour = TEXT;
/// The white keys that the keyboard does not reach.
pub(crate) const FAR_WHITE_KEY: Colour = BACKGROUND.mixed(TEXT, 128);
/// The black keys at the edge of a melody.
pub(crate) const BLACK_KEY: Colour = RAISED;

/// A step in the first and third quarter of a page.
pub(crate) const STEP: Colour = PANEL;
/// A step in the second and fourth quarter of a page.
pub(crate) const OTHER_STEP: Colour = Colour::new(33, 36, 49);
/// A step in the row of a black key.
pub(crate) const BLACK_KEY_STEP: Colour = QUIET_PANEL;
/// A step in the selected row or in the selected column.
pub(crate) const SELECTED_STEP: Colour = RAISED;
/// The step that plays now.
pub(crate) const PLAYED_STEP: Colour = Colour::new(105, 110, 119);

/// A note of full level in the centre, fully on the left, and fully on the right.
const NOTE_CENTRE: Colour = TEXT;
const NOTE_LEFT: Colour = Colour::new(122, 162, 247);
const NOTE_RIGHT: Colour = Colour::new(247, 118, 142);

/// The shades of the colour that stands for a track.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TrackShades {
    /// The colour itself.
    pub(crate) full: Colour,
    /// A clip that does not play.
    pub(crate) clip: Colour,
    /// A clip that waits for its launch, while it blinks.
    pub(crate) waiting: Colour,
    /// The part of the line around a clip that has not played yet.
    pub(crate) rest: Colour,
    /// The controls of a track that is silent.
    pub(crate) silent: Colour,
}

impl TrackShades {
    const fn new(full: Colour) -> Self {
        const fn shade(full: Colour, percent: u16) -> Colour {
            PANEL.mixed(full, percent * 256 / 100)
        }
        Self {
            full,
            clip: shade(full, 24),
            waiting: shade(full, 62),
            rest: shade(full, 35),
            silent: QUIET_PANEL.mixed(full, 108),
        }
    }
}

static TRACK_SHADES: [TrackShades; TRACKS] = [
    TrackShades::new(Colour::new(219, 75, 75)),
    TrackShades::new(Colour::new(65, 166, 181)),
    TrackShades::new(Colour::new(115, 218, 202)),
    TrackShades::new(Colour::new(187, 154, 247)),
];

pub(crate) fn track(track: TrackIndex) -> &'static TrackShades {
    let shades = TRACK_SHADES.get(usize::from(track.number()));
    shades.unwrap_or(&TRACK_SHADES[0])
}

/// Returns the colour of a note in a melody, which is the same on every track.
///
/// The hue shows the pan, and the brightness shows the level. The quietest note
/// stays visible.
pub(crate) fn note(level: Level, pan: Balance) -> Colour {
    let side = if pan.number() < 0 {
        NOTE_LEFT
    } else {
        NOTE_RIGHT
    };
    let hue = NOTE_CENTRE.mixed(side, u16::from(pan.number().unsigned_abs()) * 4);
    BACKGROUND.mixed(hue, 88 + u16::from(level.number()) * 168 / 128)
}
