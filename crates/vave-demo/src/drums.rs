use vave_dsp::{
    SAMPLE_RATE, TICK_FRAMES, exp2,
    noise::{Brightness, Noise},
    sine,
};
use vave_engine::{TickBuffer, note::pan_gains};
use vave_seq::NoteStart;

/// How a hit sounds. Each time is that in which a level falls by 60 dB.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Recipe {
    /// The pitch at the end, in hertz.
    pitch: f32,
    /// How far above its end the pitch starts, in octaves.
    fall: f32,
    /// The time constant of the fall in milliseconds.
    fall_time: f32,
    tone: f32,
    tone_time: f32,
    noise: f32,
    noise_time: f32,
    /// The centre of the noise in semitones from 3,000 Hz.
    brightness: f32,
}

const fn recipe(
    [pitch, fall, fall_time]: [f32; 3],
    [tone, tone_time]: [f32; 2],
    [noise, noise_time, brightness]: [f32; 3],
) -> Recipe {
    Recipe {
        pitch,
        fall,
        fall_time,
        tone,
        tone_time,
        noise,
        noise_time,
        brightness,
    }
}

/// The hits of the kit, in the order of its icons.
pub(crate) const KIT: [Recipe; 8] = [
    recipe([46.0, 2.6, 22.0], [1.0, 420.0], [0.25, 18.0, 0.0]),
    recipe([185.0, 0.8, 12.0], [0.5, 150.0], [1.3, 210.0, 3.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [1.5, 190.0, -14.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [0.9, 55.0, 20.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [0.9, 420.0, 19.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [0.8, 1_500.0, 14.0]),
    recipe([98.0, 1.1, 45.0], [0.9, 380.0], [0.2, 25.0, -6.0]),
    recipe([805.0, 0.0, 10.0], [0.45, 330.0], [0.1, 8.0, 12.0]),
];

/// The hits of a drier kit, which the placeholder of the sampler plays.
pub(crate) const BREAK: [Recipe; 4] = [
    recipe([62.0, 1.8, 18.0], [0.9, 190.0], [0.5, 40.0, -16.0]),
    recipe([228.0, 0.5, 10.0], [0.45, 110.0], [1.5, 170.0, -2.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [0.7, 80.0, 16.0]),
    recipe([228.0, 0.4, 10.0], [0.2, 60.0], [0.5, 60.0, -2.0]),
];

/// The hits of each chop of the placeholder, as numbers in [`BREAK`].
pub(crate) const CHOPS: [[Option<usize>; 2]; 16] = [
    [Some(0), Some(2)],
    [Some(2), None],
    [Some(1), Some(2)],
    [Some(2), Some(3)],
    [Some(3), Some(2)],
    [Some(0), Some(2)],
    [Some(1), Some(2)],
    [Some(3), None],
    [Some(0), Some(0)],
    [Some(0), None],
    [Some(1), Some(0)],
    [Some(3), Some(2)],
    [Some(2), None],
    [Some(1), None],
    [Some(1), Some(3)],
    [Some(0), Some(1)],
];

/// A voice that plays one hit after another.
#[derive(Debug)]
pub(crate) struct Hit {
    recipe: Recipe,
    noise: Noise,
    phase: u32,
    /// The octaves that the pitch still has to fall.
    fall: f32,
    transposition: f32,
    levels: [f32; 2],
    gains: [f32; 2],
}

/// Returns the factor of a level after a control tick, if it falls by 60 dB in
/// `milliseconds`.
fn decay(milliseconds: f32) -> f32 {
    exp2(-9.966 * f32::from(TICK_FRAMES) * 1_000.0 / (milliseconds * SAMPLE_RATE))
}

impl Hit {
    pub(crate) fn new(recipe: Recipe, seed: u32) -> Self {
        let brightness = Brightness::new(recipe.brightness).unwrap_or(Brightness::MAX);
        Self {
            recipe,
            noise: Noise::new(seed, brightness),
            phase: 0,
            fall: 0.0,
            transposition: 1.0,
            levels: [0.0; 2],
            gains: [0.0; 2],
        }
    }

    pub(crate) fn start(&mut self, note: NoteStart) {
        let level = f32::from(note.level().number()) / 128.0;
        self.phase = 0;
        self.fall = self.recipe.fall;
        self.transposition = exp2(f32::from(note.engine_value().number()) / 64.0);
        self.levels = [self.recipe.tone, self.recipe.noise];
        self.gains = pan_gains(0.0, note.pan().into()).map(|gain| gain * level * level);
    }

    pub(crate) fn choke(&mut self) {
        self.levels = [0.0; 2];
    }

    /// Adds the next tick to both channels.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the frequency is positive and far below the sample rate"
    )]
    pub(crate) fn add(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        if self.levels.iter().all(|level| *level < 0.000_1) {
            return;
        }
        let mut samples = [0.0; TICK_FRAMES as usize];
        let ends = [
            self.levels[0] * decay(self.recipe.tone_time),
            self.levels[1] * decay(self.recipe.noise_time),
        ];
        let steps = [
            (ends[0] - self.levels[0]) / f32::from(TICK_FRAMES),
            (ends[1] - self.levels[1]) / f32::from(TICK_FRAMES),
        ];
        self.noise.render(&mut samples);
        let hertz = self.recipe.pitch * self.transposition * exp2(self.fall);
        let step = (hertz * (4_294_967_296.0 / SAMPLE_RATE)) as u32;
        let [mut tone, mut noise] = self.levels;
        for ((sample, left), right) in samples.into_iter().zip(left).zip(right) {
            let sample = sample * noise + sine(self.phase) * tone;
            *left += sample * self.gains[0];
            *right += sample * self.gains[1];
            self.phase = self.phase.wrapping_add(step);
            tone += steps[0];
            noise += steps[1];
        }
        self.levels = ends;
        self.fall *= decay(self.recipe.fall_time * 6.9);
    }
}
