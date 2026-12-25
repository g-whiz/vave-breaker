use vave_dsp::{
    Frequency, Ramp, StereoGain, TICK_FRAMES,
    envelope::{Envelope, Release},
    exp2,
    filter::Filter,
    oscillator::{Oscillator, Shape},
};
use vave_mod::{Amount, Norm};
use vave_seq::{NoteStart, PreviousNote};

use super::{
    glide::Glide,
    settings::{Settings, Values},
    unison::Part,
};
use crate::{TickBuffer, note::pan_gains, voices::NoteFrames};

const TICK: usize = TICK_FRAMES as usize;

/// The sound of one voice: two oscillators into a filter, with an envelope after it.
#[derive(Clone, Debug)]
pub(super) struct Tone {
    oscillators: [Oscillator; 2],
    /// The pitches of the oscillators, as note numbers with a fraction.
    pitches: [f32; 2],
    shapes: [Shape; 2],
    /// The share of the second oscillator.
    mix: Ramp,
    mix_target: f32,
    filter: Filter,
    envelope: Envelope,
    /// The gains of the level, the pan, and the level of the note.
    gain: StereoGain,
    /// The loudest gain that the envelope can lead to.
    level: f32,
    glide: Glide,
    /// The gain that the level of the note and the number of its voices give.
    note_gain: f32,
    note_pan: Amount,
    part: Part,
    /// The present place between left and right, from -1 to 1.
    pan: f32,
    pan_lag: PanLag,
    is_held: bool,
    is_leaving: bool,
}

impl Tone {
    /// Adds the next tick of `tone` to both channels, in which the note `next` can start.
    ///
    /// The samples ahead of the gain go to `samples`. `last` holds those of the tick before,
    /// and it is changed to what fits the gain and the voice after this tick. What `samples`
    /// and `second` hold before has no effect.
    #[expect(
        clippy::too_many_arguments,
        reason = "one caller passes the parts of a voice and of the track"
    )]
    pub(super) fn render(
        tone: &mut Option<Self>,
        next: Option<(NoteStart, Part)>,
        frames: NoteFrames,
        settings: &Settings,
        values: &Values,
        [left, right]: [&mut TickBuffer; 2],
        [last, samples]: [&mut TickBuffer; 2],
        second: &mut TickBuffer,
    ) {
        let place = |frame: Option<u16>| frame.map(usize::from);
        let start = place(frames.start()).unwrap_or(0).min(TICK);
        let (left_before, left) = left.split_at_mut(start);
        let (right_before, right) = right.split_at_mut(start);
        let (samples_before, samples) = samples.split_at_mut(start);
        let tone = match (tone, next) {
            (Some(tone), None) => {
                tone.set(settings, values, TICK);
                tone
            }
            (Some(tone), Some((note, part))) => {
                let end = place(frames.previous_end()).filter(|end| *end < start);
                tone.add_part(end, left_before, right_before, samples_before, second);
                let factor = tone.take_over(note, part, settings, values, TICK - start);
                if (factor - 1.0).abs() > 0.0 {
                    for sample in last.iter_mut().chain(samples_before) {
                        *sample *= factor;
                    }
                }
                tone
            }
            (tone, Some((note, part))) => {
                last.fill(0.0);
                samples_before.fill(0.0);
                tone.insert(Self::new(note, part, settings, values, TICK - start))
            }
            (None, None) => return,
        };
        let end = place(frames.end()).map(|end| end.saturating_sub(start));
        tone.add_part(end, left, right, samples, second);
    }

    /// Starts `note`, of which the tick holds this number of `frames`.
    fn new(
        note: NoteStart,
        part: Part,
        settings: &Settings,
        values: &Values,
        frames: usize,
    ) -> Self {
        let mut glide = Glide::new(note, None, settings);
        glide.advance(to_f32(frames), settings);
        let note_gain = gain_of(note, part);
        let note_pan = note.pan().into();
        let level = note_gain * values.level;
        let pan = pan_of(settings, values, part, note_pan);
        let [left, right] = pan_gains(pan, Amount::ZERO).map(|gain| gain * level);
        let pitches = pitches(&glide, settings, values, part);
        let mut envelope = Envelope::new(
            settings.attack,
            settings.decay,
            settings.sustain,
            settings.release,
        );
        envelope.start();
        Self {
            oscillators: pitches
                .map(|pitch| Oscillator::with_phase(frequency(pitch), part.phase())),
            pitches,
            shapes: shapes(settings, values),
            mix: Ramp::new(values.mix),
            mix_target: values.mix,
            filter: Filter::new(settings.output, values.cutoff, values.resonance),
            envelope,
            gain: StereoGain::new(left, right),
            level,
            glide,
            note_gain,
            note_pan,
            part,
            pan,
            pan_lag: PanLag::OVER,
            is_held: true,
            is_leaving: false,
        }
    }

    /// Moves to the parameters of a tick, or of the `frames` at its end.
    #[expect(
        clippy::float_cmp,
        reason = "a pitch that differs at all needs a new frequency"
    )]
    fn set(&mut self, settings: &Settings, values: &Values, frames: usize) {
        self.glide.advance(to_f32(frames), settings);
        let pitches = pitches(&self.glide, settings, values, self.part);
        for ((oscillator, pitch), old) in self.oscillators.iter_mut().zip(pitches).zip(self.pitches)
        {
            if pitch != old {
                oscillator.set(frequency(pitch));
            }
        }
        self.pitches = pitches;
        self.shapes = shapes(settings, values);
        if (values.mix - self.mix_target).abs() > 0.0 {
            self.mix.set_target(values.mix, TICK_FRAMES);
            self.mix_target = values.mix;
        }
        self.filter
            .set(settings.output, values.cutoff, values.resonance);
        self.envelope.set(
            settings.attack,
            settings.decay,
            settings.sustain,
            if self.is_leaving {
                Release::MIN
            } else {
                settings.release
            },
        );
        self.level = self.note_gain * values.level;
        self.pan = pan_of(settings, values, self.part, self.note_pan) + self.pan_lag.advance();
        let [left, right] = pan_gains(self.pan, Amount::ZERO).map(|gain| gain * self.level);
        self.gain.set(left, right);
    }

    /// Goes on with `note` in place of the old one, with the present loudness.
    ///
    /// Returns the factor from the samples ahead of the old gain to those ahead of the new
    /// one.
    fn take_over(
        &mut self,
        note: NoteStart,
        part: Part,
        settings: &Settings,
        values: &Values,
        frames: usize,
    ) -> f32 {
        let is_connected = note
            .glide()
            .is_some_and(|glide| glide.previous() == PreviousNote::Connected);
        let is_legato = settings.is_legato && is_connected && self.is_held;
        let note_gain = gain_of(note, part);
        self.gain.scale(note_gain / self.note_gain);
        let factor = self.note_gain / note_gain;
        self.envelope.scale(factor);
        self.note_gain = note_gain;
        self.part = part;
        self.note_pan = note.pan().into();
        self.pan_lag = PanLag::new(self.pan - pan_of(settings, values, part, self.note_pan));
        self.glide = Glide::new(note, Some(&self.glide), settings);
        self.is_held = true;
        self.is_leaving = false;
        self.set(settings, values, frames);
        if !is_legato {
            self.envelope.start();
        }
        factor
    }

    /// Releases the note at once and as fast as possible.
    pub(super) fn leave(&mut self) {
        self.is_leaving = true;
        self.release();
    }

    fn release(&mut self) {
        self.is_held = false;
        self.envelope.release();
    }

    /// Returns whether the voice stays silent until another note starts.
    pub(super) const fn is_over(&self) -> bool {
        self.envelope.is_finished()
    }

    /// Returns the gains between the samples of the voice and the output.
    pub(super) const fn gain(&self) -> &StereoGain {
        &self.gain
    }

    /// Returns the present gain of the voice, by which the quietest voices are found.
    pub(super) fn loudness(&self) -> f32 {
        self.level * self.envelope.level()
    }

    /// Adds the next frames to both channels, of which the note ends at `end`. The samples
    /// ahead of the gain go to `samples`, which has the length of the channels.
    fn add_part(
        &mut self,
        end: Option<usize>,
        left: &mut [f32],
        right: &mut [f32],
        samples: &mut [f32],
        second: &mut TickBuffer,
    ) {
        let (second, _) = second.split_at_mut(samples.len().min(TICK));
        self.render_oscillators(samples, second);
        self.filter.process_mono(samples);
        if let Some(end) = end {
            let (held, released) = samples.split_at_mut(end.min(samples.len()));
            self.envelope.process(held);
            self.release();
            self.envelope.process(released);
        } else {
            self.envelope.process(samples);
        }
        self.gain.add(samples, left, right);
    }

    fn render_oscillators(&mut self, output: &mut [f32], second: &mut [f32]) {
        for ((oscillator, shape), samples) in self
            .oscillators
            .iter_mut()
            .zip(self.shapes)
            .zip([&mut *output, &mut *second])
        {
            oscillator.render(shape, samples);
        }
        self.mix.blend(output, second);
    }
}

/// How far a voice still lies from the place of the note that took it over.
///
/// The distance shrinks over several ticks, because a jump within one tick clicks.
#[derive(Clone, Copy, Debug)]
struct PanLag {
    distance: f32,
    ticks: u8,
}

impl PanLag {
    const TICKS: u8 = 8;
    const OVER: Self = Self::new(0.0);

    const fn new(distance: f32) -> Self {
        Self {
            distance,
            ticks: Self::TICKS,
        }
    }

    /// Moves on by a tick and returns the distance at its end.
    fn advance(&mut self) -> f32 {
        self.ticks = self.ticks.saturating_sub(1);
        let left = f32::from(self.ticks) / f32::from(Self::TICKS);
        self.distance * left * left * (3.0 - 2.0 * left)
    }
}

/// Returns the place of a voice between left and right, from -1 to 1.
fn pan_of(settings: &Settings, values: &Values, part: Part, note: Amount) -> f32 {
    (values.pan + part.place() * settings.spread + note.to_f32()).clamp(-1.0, 1.0)
}

fn shapes(settings: &Settings, values: &Values) -> [Shape; 2] {
    let [first, second] = settings.has_pulse;
    let [first_width, second_width] = values.widths;
    [(first, first_width), (second, second_width)].map(|(has_pulse, width)| {
        if has_pulse {
            Shape::Pulse(width)
        } else {
            Shape::Saw
        }
    })
}

fn pitches(glide: &Glide, settings: &Settings, values: &Values, part: Part) -> [f32; 2] {
    let pitch = glide.semitones() + part.place() * settings.detune;
    values.intervals.map(|interval| pitch + interval)
}

fn frequency(pitch: f32) -> Frequency {
    let octaves = (pitch - 69.0) * (1.0 / 12.0);
    Frequency::limited(440.0 * exp2(octaves))
}

fn gain_of(note: NoteStart, part: Part) -> f32 {
    let level = Norm::from(note.level()).to_f32();
    level * level * part.gain()
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a tick has few frames, which an f32 holds exactly"
)]
const fn to_f32(frames: usize) -> f32 {
    frames as f32
}
