use crate::gain::{FADE_SHAPE, FadeOut, POINT_FRAMES};

/// A gain that moves between 0 and 1 without a click, for a signal that is switched on and
/// off while it sounds.
///
/// It moves along the curve of [`FadeOut`] and takes as long, in either direction. The curve
/// consists of straight parts of [`POINT_FRAMES`](Self::POINT_FRAMES) frames, and the switch
/// gives the gain at the end of each.
///
/// # Examples
///
/// ```
/// use vave_dsp::Switch;
///
/// let mut mute = Switch::new(true);
/// mute.set(false);
/// let gains = [(); 8].map(|()| mute.advance());
/// assert_eq!((gains[3], gains[7]), (0.5, 0.0));
/// assert_eq!(mute.advance(), 0.0);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Switch {
    is_wanted: bool,
    /// The end to which the gain moves, or at which it rests.
    is_on: bool,
    points: usize,
}

impl Switch {
    /// The number of frames from one gain to the next.
    pub const POINT_FRAMES: u16 = POINT_FRAMES;

    /// Creates a switch that rests at 1 if `is_on`, and at 0 otherwise.
    #[must_use]
    pub const fn new(is_on: bool) -> Self {
        Self {
            is_wanted: is_on,
            is_on,
            points: FADE_SHAPE.len(),
        }
    }

    /// Chooses the end to which the gain moves.
    ///
    /// A movement that has begun goes on to its end first, because a turn in the middle of
    /// the curve would click. The other one follows at most [`FadeOut::FRAMES`] frames
    /// later, and only the last choice counts. The function is safe to call in the audio
    /// path.
    pub const fn set(&mut self, is_on: bool) {
        self.is_wanted = is_on;
    }

    /// Returns whether the gain stays where it is until the next choice of the other end.
    #[must_use]
    pub const fn is_resting(&self) -> bool {
        self.points >= FADE_SHAPE.len() && self.is_wanted == self.is_on
    }

    /// Moves one part of the curve ahead and returns the gain at its end.
    ///
    /// The function is safe to call in the audio path.
    pub fn advance(&mut self) -> f32 {
        if self.points >= FADE_SHAPE.len() && self.is_wanted != self.is_on {
            self.is_on = self.is_wanted;
            self.points = 0;
        }
        let rest = FADE_SHAPE.get(self.points).copied().unwrap_or(0.0);
        self.points = (self.points + 1).min(FADE_SHAPE.len());
        if self.is_on { 1.0 - rest } else { rest }
    }
}

const _: () = assert!(
    FadeOut::FRAMES == FADE_SHAPE.len() * Switch::POINT_FRAMES as usize,
    "a switch takes as long as a fade"
);
