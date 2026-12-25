//! A second kit, which follows the plain rules without a thought for time and memory.

use vave_dsp::{
    Frequency, RingDown, SAMPLE_RATE, StereoGain,
    decoder::{self, Speed},
    drums::{
        Amount, FallTime, Hold, Shift, Sweep, clap,
        clap::{BurstDecay, Clap, Spacing},
        kick,
        kick::Kick,
        metal,
        metal::{Kind, Loops, Metal, Oscillators},
        presets::Sound,
        snare,
        snare::Snare,
    },
    envelope::{Attack, Decay, Envelope, Release, Sustain},
    fm::{Feedback, FmPair, Index, Ratio},
    noise::{Brightness, Noise},
    three_bit,
};
use vave_engine::{KIT, Recording, SampleFormat, kit::model_descriptor};
use vave_mod::{Descriptor, Norm, Sum, hash};

use super::{
    models::PRESETS,
    stage::{Hit, KICK_808, NOISE, PITCH, TICK, number},
};

/// The stored values of all parameters of a kit, by their numbers.
pub(super) type Norms = [Norm; 128];

/// Returns the parameter of the kit with a number.
pub(super) fn descriptor(number: u8) -> &'static Descriptor {
    let mut parameters = KIT.parameters().iter();
    parameters
        .find(|parameter| parameter.number() == number)
        .unwrap()
}

/// The values of one hit, by the numbers of its parameters.
#[derive(Clone, Copy)]
struct Values {
    entry: u8,
    numbers: [f32; 16],
    /// `Pitch` with what the note adds.
    pitch: f32,
}

impl Values {
    fn new(norms: &Norms, hit: &Hit) -> Self {
        let of = |place: u8| {
            let norm = norms[usize::from(place)];
            let parameter = descriptor(place);
            (norm, parameter.curve().apply(Sum::new(norm.to_f32())))
        };
        let first = 16 * hit.number;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a list has at most 128 names"
        )]
        let entry = of(first).1 as u8;
        let mut numbers = [0.0; 16];
        for (own, value) in (0..15).zip(&mut numbers) {
            let (norm, plain) = of(first + own);
            *value = model_descriptor(entry, own).map_or(plain, |parameter| {
                parameter.curve().apply(Sum::new(norm.to_f32()))
            });
        }
        let pitch = norms[usize::from(PITCH)].to_f32() + f32::from(hit.pitch) / 64.0;
        let pitch = descriptor(PITCH).curve().apply(Sum::new(pitch));
        Self {
            entry,
            numbers,
            pitch: pitch + f32::from(hit.offset) / 100.0,
        }
    }

    fn at(&self, number: u8) -> f32 {
        self.numbers[usize::from(number)]
    }

    fn shift(&self, number: u8) -> Shift {
        Shift::new((self.at(number) + self.pitch).clamp(-64.0, 64.0)).unwrap()
    }

    fn frequency(&self, semitones: f32) -> Frequency {
        let hertz = self.at(4) * 2.0_f32.powf((semitones + self.pitch) / 12.0);
        let ends = [Frequency::MIN, Frequency::MAX].map(Frequency::hertz);
        Frequency::new(hertz.clamp(ends[0], ends[1])).unwrap()
    }

    fn kick(&self) -> kick::Settings {
        kick::Settings {
            click: amount(self.at(1)),
            click_tone: self.shift(2),
            level: amount(self.at(3)),
            frequency: self.frequency(0.0),
            sweep: Sweep::new(self.at(5)).unwrap(),
            sweep_time: fall(self.at(6)),
            hold: Hold::new(self.at(7)).unwrap(),
            click_noise: amount(self.at(8)),
            decay: fall(self.at(9)),
            click_decay: fall(self.at(12)),
            drive: amount(self.at(13)),
        }
    }

    fn snare(&self) -> snare::Settings {
        snare::Settings {
            noise: amount(self.at(1)),
            noise_tone: self.shift(2),
            level: amount(self.at(3)),
            frequency: self.frequency(0.0),
            sweep: Sweep::new(self.at(5)).unwrap(),
            sweep_time: fall(self.at(6)),
            ratio: Ratio::new(self.at(7)).unwrap(),
            balance: amount(self.at(8)),
            decay: fall(self.at(9)),
            noise_decay: fall(self.at(12)),
            drive: amount(self.at(13)),
        }
    }

    fn metal(&self) -> metal::Settings {
        metal::Settings {
            second: amount(self.at(1)),
            tone: self.shift(2),
            level: amount(self.at(3)),
            low_cut: self.shift(4),
            swell: amount(self.at(5)),
            attack_time: fall(self.at(6)),
            bite: amount(self.at(7)),
            attack: amount(self.at(8)),
            decay: fall(self.at(9)),
            second_decay: fall(self.at(12)),
            swell_time: fall(self.at(13)),
        }
    }

    fn clap(&self) -> clap::Settings {
        clap::Settings {
            tail: amount(self.at(1)),
            tone: self.shift(2),
            level: amount(self.at(3)),
            low_cut: self.shift(4),
            spacing: Spacing::new(self.at(5)).unwrap(),
            decay: BurstDecay::new(self.at(9)).unwrap(),
            tail_decay: fall(self.at(12)),
        }
    }
}

fn amount(value: f32) -> Amount {
    Amount::new(value).unwrap()
}

fn fall(seconds: f32) -> FallTime {
    FallTime::new(seconds).unwrap()
}

/// A tone with a recording or with noise.
struct Hybrid {
    tone: FmPair,
    sweep: f32,
    sample: Sample,
    envelopes: [Envelope; 2],
    gains: StereoGain,
    values: Values,
}

enum Sample {
    Nothing,
    Noise(Noise),
    ThreeBit(three_bit::Decoder),
    FourBit(decoder::Decoder),
}

impl Hybrid {
    fn new(values: Values, seed: u32, recordings: &[Recording<'_>]) -> Self {
        let sample = if values.entry == NOISE {
            Sample::Noise(Noise::new(seed, brightness(&values)))
        } else if let Some(recording) = recording(recordings, values.entry) {
            let start = speed(&values, recording);
            match recording.format() {
                SampleFormat::ThreeBit => Sample::ThreeBit(three_bit::Decoder::new(start)),
                SampleFormat::FourBit => Sample::FourBit(decoder::Decoder::new(start)),
            }
        } else {
            Sample::Nothing
        };
        let (ratio, index, feedback) = colour(&values);
        Self {
            tone: FmPair::new(values.frequency(values.at(5)), ratio, index, feedback),
            sweep: 1.0,
            sample,
            envelopes: [9, 12].map(|number| {
                let mut envelope = Envelope::new(
                    Attack::MIN,
                    decay(values.at(number)),
                    Sustain::MIN,
                    Release::MIN,
                );
                envelope.start();
                envelope.scale(f32::INFINITY);
                envelope
            }),
            gains: StereoGain::new(values.at(3), values.at(1)),
            values,
        }
    }

    fn set(&mut self, values: Values, recordings: &[Recording<'_>]) {
        if values.entry == self.values.entry {
            self.values = values;
            self.gains.set(values.at(3), values.at(1));
            for (envelope, number) in self.envelopes.iter_mut().zip([9, 12]) {
                envelope.set(
                    Attack::MIN,
                    decay(values.at(number)),
                    Sustain::MIN,
                    Release::MIN,
                );
            }
            match (&mut self.sample, recording(recordings, values.entry)) {
                (Sample::Noise(noise), _) => noise.set(brightness(&values)),
                (Sample::ThreeBit(decoder), Some(recording)) => {
                    decoder.set(speed(&values, recording));
                }
                (Sample::FourBit(decoder), Some(recording)) => {
                    decoder.set(speed(&values, recording));
                }
                _ => {}
            }
        }
        let (ratio, index, feedback) = colour(&self.values);
        let frequency = self.values.frequency(self.values.at(5) * self.sweep);
        self.tone.set(frequency, ratio, index, feedback);
    }

    fn render(&mut self, recordings: &[Recording<'_>], output: &mut [f32]) {
        let mut samples = vec![0.0; output.len()];
        let recording = recording(recordings, self.values.entry);
        let has_played = match &mut self.sample {
            Sample::Nothing => true,
            Sample::Noise(noise) => {
                noise.render(&mut samples);
                false
            }
            Sample::ThreeBit(decoder) => {
                let recording = recording.unwrap();
                recording.render_three_bit(decoder, &mut samples).unwrap();
                recording.has_played(decoder)
            }
            Sample::FourBit(decoder) => {
                let recording = recording.unwrap();
                recording.render_four_bit(decoder, &mut samples).unwrap();
                recording.has_played_four_bit(decoder)
            }
        };
        if has_played {
            self.sample = Sample::Nothing;
        }
        self.tone.render(output);
        self.envelopes[0].process(output);
        self.envelopes[1].process(&mut samples);
        self.gains.process(output, &mut samples);
        for (output, sample) in output.iter_mut().zip(samples) {
            *output += sample;
        }
        #[expect(clippy::cast_precision_loss, reason = "a tick has few frames")]
        let seconds = output.len() as f32 / SAMPLE_RATE;
        let time = self.values.at(6).max(Decay::MIN.seconds());
        self.sweep *= 10.0_f32.powf(-3.0 * seconds / time);
    }

    fn level(&self) -> f32 {
        let sample = if matches!(self.sample, Sample::Nothing) {
            0.0
        } else {
            self.envelopes[1].level() * self.values.at(1)
        };
        self.envelopes[0].level() * self.values.at(3) + sample
    }
}

fn recording<'a>(recordings: &'a [Recording<'a>], entry: u8) -> Option<&'a Recording<'a>> {
    recordings.get(usize::from(entry.checked_sub(1)?))
}

fn brightness(values: &Values) -> Brightness {
    let ends = [Brightness::MIN, Brightness::MAX].map(Brightness::semitones);
    Brightness::new((values.at(2) + values.pitch).clamp(ends[0], ends[1])).unwrap()
}

fn speed(values: &Values, recording: &Recording<'_>) -> Speed {
    let factor = 2.0_f32.powf((values.at(2) + values.pitch) / 12.0);
    let speed = recording.sample_rate() / SAMPLE_RATE * factor;
    Speed::new(speed.clamp(Speed::MIN.value(), Speed::MAX.value())).unwrap()
}

fn colour(values: &Values) -> (Ratio, Index, Feedback) {
    (
        Ratio::new(values.at(7)).unwrap(),
        Index::new(values.at(8)).unwrap(),
        Feedback::new(values.at(13)).unwrap(),
    )
}

fn decay(seconds: f32) -> Decay {
    Decay::new(seconds.max(Decay::MIN.seconds())).unwrap()
}

enum Kernel {
    Hybrid(Hybrid),
    Kick(Kick),
    Snare(Snare),
    Metal(Kind, Metal),
    Clap(Clap),
}

impl Kernel {
    fn new(values: Values, seed: u32, recordings: &[Recording<'_>]) -> Self {
        let Some(place) = values.entry.checked_sub(KICK_808) else {
            return Self::Hybrid(Hybrid::new(values, seed, recordings));
        };
        match PRESETS[usize::from(place)].sound {
            Sound::Kick(kind, _) => Self::Kick(Kick::new(kind, seed, values.kick())),
            Sound::Snare(kind, _) => Self::Snare(Snare::new(kind, seed, values.snare())),
            Sound::Metal(kind, _) => Self::Metal(kind, Metal::new(kind, seed, values.metal())),
            Sound::Clap(kind, _) => Self::Clap(Clap::new(kind, seed, values.clap())),
            sound => panic!("{sound:?} is new"),
        }
    }

    fn set(&mut self, values: Values) {
        match self {
            Self::Hybrid(_) => {}
            Self::Kick(kick) => kick.set(values.kick()),
            Self::Snare(snare) => snare.set(values.snare()),
            Self::Metal(_, metal) => metal.set(values.metal()),
            Self::Clap(clap) => clap.set(values.clap()),
        }
    }

    /// Returns the level that counts when a hit has to give way, in which a band that swells
    /// in is there at once.
    fn level(&self) -> f32 {
        match self {
            Self::Hybrid(hybrid) => hybrid.level(),
            Self::Kick(kick) => kick.level(),
            Self::Snare(snare) => snare.level(),
            Self::Metal(Kind::Cymbal | Kind::Cowbell, metal) => metal.level_after_swell(),
            Self::Metal(_, metal) => metal.level(),
            Self::Clap(clap) => clap.level(),
        }
    }

    fn level_within_reach(&self) -> f32 {
        match self {
            Self::Snare(snare) => snare.level_at_any_balance(),
            _ => self.level(),
        }
    }

    fn is_finished(&self) -> bool {
        match self {
            Self::Hybrid(hybrid) => hybrid.level() == 0.0,
            Self::Kick(kick) => kick.is_finished(),
            Self::Snare(snare) => snare.is_finished(),
            Self::Metal(_, metal) => metal.is_finished(),
            Self::Clap(clap) => clap.is_finished(),
        }
    }
}

struct Playing {
    hit: Hit,
    entry: u8,
    group: u32,
    kernel: Kernel,
    gain: StereoGain,
    level: f32,
    last: [[f32; TICK]; 2],
}

/// The hits in the order in which they started.
pub(super) struct ReferenceKit<'a> {
    hits: Vec<Playing>,
    ring_down: RingDown,
    oscillators: Option<Oscillators>,
    loops: Loops<'a>,
    recordings: Vec<Recording<'a>>,
    /// The seed of the track.
    pub(super) seed: u32,
    pub(super) dropped: u32,
}

impl<'a> ReferenceKit<'a> {
    pub(super) fn new(loops: Loops<'a>, recordings: &[Recording<'a>]) -> Self {
        Self {
            hits: Vec::new(),
            ring_down: RingDown::new(),
            oscillators: None,
            loops,
            recordings: recordings.to_vec(),
            seed: 0,
            dropped: 0,
        }
    }

    fn stop(&mut self, place: usize) {
        let ended = self.hits.remove(place);
        let [first, second] = &ended.last;
        self.ring_down.stop([first, second], &ended.gain);
    }

    /// Renders a tick, in which `notes` start in their order. Their frames count from the
    /// start of the tick.
    pub(super) fn tick(&mut self, norms: &Norms, notes: &[Hit]) -> [[f32; TICK]; 2] {
        let mut starting: Vec<Hit> = Vec::new();
        for note in notes
            .iter()
            .filter(|note| note.level > 0 && note.number < 8)
        {
            if let Some(place) = starting.iter().position(|hit| hit.number == note.number) {
                starting.remove(place);
            } else if let Some(place) = self.place(|playing| playing.hit.number == note.number) {
                self.stop(place);
            } else if self.hits.len() + starting.len() == 4 {
                let loudness = self.hits.iter().map(|hit| hit.kernel.level() * hit.level);
                let quietest = loudness.enumerate().min_by(|a, b| a.1.total_cmp(&b.1));
                match quietest {
                    Some((place, _)) => self.stop(place),
                    None => drop(starting.remove(0)),
                }
            }
            starting.push(*note);
        }
        let mut young: Vec<Playing> = Vec::new();
        for note in starting {
            let values = Values::new(norms, &note);
            let seed = hash(self.seed, &[u32::from_be_bytes(*b"hit "), note.count]);
            let group = values.at(number::CHOKE).to_bits();
            if group != 0 {
                while let Some(place) = self.place(|playing| playing.group == group) {
                    self.stop(place);
                }
                let before = young.len();
                young.retain(|playing| playing.group != group);
                self.dropped += u32::try_from(before - young.len()).unwrap();
            }
            let kernel = Kernel::new(values, seed, &self.recordings);
            let is_metal = |kernel: &Kernel| matches!(kernel, Kernel::Metal(..));
            let mut others = self.hits.iter().chain(&young);
            if is_metal(&kernel) && !others.any(|other| is_metal(&other.kernel)) {
                self.oscillators = Some(Oscillators::new(seed));
            }
            let (level, [left, right]) = gains(&values, &note);
            young.push(Playing {
                hit: note,
                entry: values.entry,
                group,
                kernel,
                gain: StereoGain::new(left, right),
                level,
                last: [[0.0; TICK]; 2],
            });
        }
        for playing in &mut self.hits {
            let values = Values::new(norms, &playing.hit);
            let (level, [left, right]) = gains(&values, &playing.hit);
            playing.level = level;
            playing.gain.set(left, right);
            if let Kernel::Hybrid(hybrid) = &mut playing.kernel {
                hybrid.set(values, &self.recordings);
            } else if values.entry == playing.entry {
                playing.kernel.set(values);
            }
            playing.hit.frame = 0;
        }
        self.hits.append(&mut young);
        self.render()
    }

    fn place(&self, is_it: impl Fn(&Playing) -> bool) -> Option<usize> {
        self.hits.iter().position(is_it)
    }

    fn render(&mut self) -> [[f32; TICK]; 2] {
        let [mut left, mut right] = [[0.0; TICK]; 2];
        let metal = |playing: &&Playing| matches!(playing.kernel, Kernel::Metal(..));
        let first = self
            .hits
            .iter()
            .filter(metal)
            .map(|playing| playing.hit.frame);
        let [mut pair, mut all, mut wide] = [[0.0; TICK]; 3];
        if let Some(first) = first.min() {
            let oscillators = self.oscillators.as_mut().unwrap();
            oscillators
                .clone()
                .render_wide(self.loops, &mut wide[first..]);
            oscillators.render(self.loops, &mut pair[first..], &mut all[first..]);
        }
        for playing in &mut self.hits {
            let start = playing.hit.frame;
            let mut samples = [0.0; TICK];
            let output = &mut samples[start..];
            match &mut playing.kernel {
                Kernel::Hybrid(hybrid) => hybrid.render(&self.recordings, output),
                Kernel::Kick(kick) => kick.render(output),
                Kernel::Snare(snare) => snare.render(output),
                Kernel::Metal(Kind::Cowbell, metal) => metal.render(&pair[start..], output),
                Kernel::Metal(Kind::Cymbal, metal) => metal.render(&wide[start..], output),
                Kernel::Metal(_, metal) => metal.render(&all[start..], output),
                Kernel::Clap(clap) => clap.render(output),
            }
            playing
                .gain
                .add(&samples[start..], &mut left[start..], &mut right[start..]);
            playing.last = [playing.last[1], samples];
        }
        self.ring_down.add(&mut left, &mut right);
        while let Some(place) = self.place(|playing| {
            let note = (f32::from(playing.hit.level) / 128.0).powi(2);
            playing.kernel.is_finished() || playing.kernel.level_within_reach() * note < 0.000_1
        }) {
            self.stop(place);
        }
        [left, right]
    }
}

/// Returns the level of a hit and its gains for both channels.
fn gains(values: &Values, note: &Hit) -> (f32, [f32; 2]) {
    let level = (f32::from(note.level) / 128.0).powi(2) * values.at(number::LEVEL);
    let pan = (values.at(number::PAN) + f32::from(note.pan) / 64.0).clamp(-1.0, 1.0);
    let angle = (pan + 1.0) * core::f32::consts::FRAC_PI_4;
    (level, [level * angle.cos(), level * angle.sin()])
}
