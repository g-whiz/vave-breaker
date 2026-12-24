use vave_dsp::exp2;
use vave_seq::{NoteStart, PreviousNote, TunedPitch};

use super::settings::{GlideCurve, Settings};

/// The pitch of a note on its way from that of an earlier one.
#[derive(Clone, Copy, Debug)]
pub(super) struct Glide {
    from: f32,
    to: TunedPitch,
    /// The part of the way that has passed, from 0 to 1.
    progress: f32,
    curve: GlideCurve,
}

impl Glide {
    /// Starts the pitch of `note`. `previous` is that of the voice that the note takes over.
    pub(super) fn new(note: NoteStart, previous: Option<&Self>, settings: &Settings) -> Self {
        let to = note.pitch();
        let start = note.glide().filter(|glide| {
            settings.glides_after_rest || glide.previous() == PreviousNote::Connected
        });
        let from = start.map(|glide| match previous {
            Some(previous) if previous.to == glide.from() => previous.semitones(),
            _ => glide.from().semitones(),
        });
        Self {
            from: from.unwrap_or_else(|| to.semitones()),
            to,
            progress: if from.is_some() { 0.0 } else { 1.0 },
            curve: settings.glide_curve,
        }
    }

    pub(super) fn advance(&mut self, frames: f32, settings: &Settings) {
        self.progress = (self.progress + frames * settings.glide_rate).min(1.0);
    }

    /// Returns the present pitch as a note number with a fraction.
    pub(super) fn semitones(&self) -> f32 {
        const END: f32 = 1.0 / 256.0;
        let to = self.to.semitones();
        if self.progress >= 1.0 {
            return to;
        }
        let rest = match self.curve {
            GlideCurve::Even => 1.0 - self.progress,
            GlideCurve::Settling => (exp2(-8.0 * self.progress) - END) / (1.0 - END),
        };
        to + (self.from - to) * rest
    }
}
