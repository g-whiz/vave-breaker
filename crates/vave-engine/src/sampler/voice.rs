use vave_dsp::{
    FadeOut, SAMPLE_RATE, StereoGain, TICK_FRAMES,
    decoder::Speed,
    envelope::{Attack, Decay, Envelope, Release, Sustain},
    exp2,
    three_bit::Decoder,
};
use vave_mod::{Amount, Norm, TrackModulation, VoiceIndex};
use vave_seq::NoteStart;

use super::Table;
use crate::{
    Recording, TickBuffer,
    chops::Chop,
    note::pan_gains,
    voices::{NoteFrames, Tail},
};

const TICK: usize = TICK_FRAMES as usize;

const QUARTER_NOTES_PER_BAR: f32 = 4.0;

/// The numbers of the parameters.
mod number {
    pub(super) const SPEED: u8 = 0;
    pub(super) const PITCH: u8 = 1;
    pub(super) const ATTACK: u8 = 2;
    pub(super) const RELEASE: u8 = 3;
    pub(super) const LEVEL: u8 = 4;
    pub(super) const PAN: u8 = 5;
}

/// The parameters of a chop in a tick.
#[derive(Clone, Copy, Debug)]
pub(super) struct Values {
    follows_tempo: bool,
    /// The factor that `Pitch` gives to the speed.
    pitch_factor: f32,
    attack: Attack,
    release: Release,
    level: f32,
    pan: f32,
}

impl Values {
    pub(super) fn read(table: &Table, modulation: &TrackModulation, voice: VoiceIndex) -> Self {
        let of_track = |number| table.track_value(modulation, number);
        let of_voice = |number| table.voice_value(modulation, number, voice);
        let attack = of_track(number::ATTACK);
        let release = of_track(number::RELEASE);
        Self {
            follows_tempo: of_track(number::SPEED) > 0.5,
            pitch_factor: exp2(of_voice(number::PITCH) * (1.0 / 12.0)),
            attack: Attack::new(attack.clamp(Attack::MIN.seconds(), Attack::MAX.seconds()))
                .unwrap_or(Attack::MIN),
            release: Release::new(release.clamp(Release::MIN.seconds(), Release::MAX.seconds()))
                .unwrap_or(Release::MIN),
            level: of_voice(number::LEVEL),
            pan: of_voice(number::PAN),
        }
    }

    fn envelope(&self) -> (Attack, Decay, Sustain, Release) {
        (self.attack, Decay::MIN, Sustain::MAX, self.release)
    }

    fn gains(&self, note_gain: f32, note_pan: Amount) -> [f32; 2] {
        pan_gains(self.pan, note_pan).map(|gain| gain * note_gain * self.level)
    }

    pub(super) fn speed(&self, recording: &Recording<'_>, quarter_notes_per_frame: f32) -> Speed {
        let original = if self.follows_tempo {
            to_f32(recording.samples()) * quarter_notes_per_frame
                / (QUARTER_NOTES_PER_BAR * f32::from(recording.bars()))
        } else {
            recording.sample_rate() / SAMPLE_RATE
        };
        let speed = original * self.pitch_factor;
        Speed::new(speed.clamp(Speed::MIN.value(), Speed::MAX.value())).unwrap_or(Speed::MIN)
    }
}

/// The sounding chop.
#[derive(Clone, Debug)]
pub(super) struct Voice {
    /// The chop as it was when its note started.
    chop: Chop,
    decoder: Decoder,
    /// The speed of the last tick, or `None` before the first one.
    speed: Option<Speed>,
    envelope: Envelope,
    /// The gains of the level, the pan, and the level of the note.
    gain: StereoGain,
    /// What takes the place of `gain` shortly before the end of the chop.
    fade: Option<FadeOut>,
    /// The gain that the level of the note gives.
    note_gain: f32,
    note_pan: Amount,
    has_ended: bool,
}

impl Voice {
    pub(super) fn new(note: NoteStart, chop: Chop, values: &Values) -> Self {
        let level = Norm::from(note.level()).to_f32();
        let (note_gain, note_pan) = (level * level, note.pan().into());
        let [left, right] = values.gains(note_gain, note_pan);
        let (attack, decay, sustain, release) = values.envelope();
        let mut envelope = Envelope::new(attack, decay, sustain, release);
        envelope.start();
        let mut decoder = Decoder::new(Speed::MIN);
        decoder.start_at(chop.start());
        Self {
            chop,
            decoder,
            speed: None,
            envelope,
            gain: StereoGain::new(left, right),
            fade: None,
            note_gain,
            note_pan,
            has_ended: false,
        }
    }

    pub(super) const fn chop(&self) -> Chop {
        self.chop
    }

    /// Moves to the parameters of a tick. The gains of a new chop are already there.
    pub(super) fn set(&mut self, values: &Values) {
        let (attack, decay, sustain, release) = values.envelope();
        self.envelope.set(attack, decay, sustain, release);
        let [left, right] = values.gains(self.note_gain, self.note_pan);
        self.gain.set(left, right);
    }

    /// Moves to the speed of a tick, and returns the number of frames up to the last sample
    /// of `recording`, which ends with the chop.
    ///
    /// A rising speed stops before the chop would end within its fade. Without this limit, a
    /// fast rise could cut a loud tone off.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a fade has few frames, and a cast of a negative or a large number stops at the end of the range"
    )]
    pub(super) fn set_speed(&mut self, wanted: Speed, recording: &Recording<'_>) -> usize {
        let left = recording.samples_left(&self.decoder);
        let fade = self.fade.as_ref();
        let fade_frames = fade.map_or(FadeOut::FRAMES, FadeOut::frames_left);
        let speed = match self.speed {
            Some(last) => {
                let largest = (left / fade_frames as f32).max(last.value());
                Speed::new(wanted.value().min(largest)).unwrap_or(last)
            }
            None => wanted,
        };
        self.speed = Some(speed);
        self.decoder.set(speed);
        (left / speed.value() + 1.0) as usize
    }

    /// Adds the next tick to both channels, or the part of it from the start of the note on.
    /// Returns whether the recording could be played.
    ///
    /// `recording` ends with the chop, `frames_left` frames after the start of the part. The
    /// samples ahead of the gain go to `samples`.
    pub(super) fn add(
        &mut self,
        recording: &Recording<'_>,
        frames_left: usize,
        frames: NoteFrames,
        samples: &mut TickBuffer,
        [left, right]: [&mut TickBuffer; 2],
    ) -> bool {
        let start = frames.start().map_or(0, usize::from).min(TICK);
        let frames_left = start.saturating_add(frames_left);
        let (before, sounding) = samples.split_at_mut(start);
        before.fill(0.0);
        if recording
            .render_three_bit(&mut self.decoder, sounding)
            .is_err()
        {
            return false;
        }
        self.has_ended = recording.has_played(&self.decoder);
        if let Some(end) = frames.end() {
            let held = usize::from(end).saturating_sub(start).min(sounding.len());
            let (held, released) = sounding.split_at_mut(held);
            self.envelope.process(held);
            self.envelope.release();
            self.envelope.process(released);
        } else {
            self.envelope.process(sounding);
        }
        if self.fade.is_none() && frames_left < FadeOut::FRAMES + TICK {
            self.fade = Some(self.gain.fade_out());
        }
        if let Some(fade) = &mut self.fade {
            fade.end_within(frames_left);
            fade.add(samples, left, right);
        } else {
            let ((_, left), (_, right)) = (left.split_at_mut(start), right.split_at_mut(start));
            self.gain.add(sounding, left, right);
        }
        true
    }

    /// Returns the gains between the samples of the chop and the output.
    pub(super) fn gain(&self) -> StereoGain {
        self.fade.as_ref().map_or(self.gain, FadeOut::gain)
    }

    /// Goes on in `tail`, in place of the chop that it held.
    pub(super) fn fade_out(self, tail: &mut Tail) {
        let fade = self.fade.unwrap_or_else(|| self.gain.fade_out());
        tail.start(self.chop, self.decoder, self.envelope.level(), fade);
    }

    /// Returns whether the chop stays silent.
    pub(super) fn is_over(&self) -> bool {
        self.has_ended
            || self.envelope.is_finished()
            || self.fade.as_ref().is_some_and(FadeOut::is_over)
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a relative error of 2 to the power of -24 changes no pitch that can be heard"
)]
const fn to_f32(samples: u32) -> f32 {
    samples as f32
}
