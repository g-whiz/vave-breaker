use vave_dsp::drums::metal::Loops;
use vave_engine::{Fault, KIT, Recording, SampleFormat};
use vave_mod::{Norm, PatchChange};

use super::{
    reference::{Norms, ReferenceKit},
    stage::{
        COWBELL, CYMBAL, Hit, NOISE, PITCH, Stage, choke, hit, largest, memory, number, sound,
    },
};
use crate::random::Random;

const LAST: u8 = 80;

/// Both kits with the same settings and notes.
struct Pair<'a> {
    stage: Stage<'a>,
    reference: ReferenceKit<'a>,
    norms: Norms,
    largest_error: f32,
}

impl<'a> Pair<'a> {
    fn new(
        memory: &'a mut [i16; vave_dsp::drums::metal::LOOP_SAMPLES],
        second: Loops<'a>,
        recordings: &[Recording<'a>],
    ) -> Self {
        Self {
            stage: Stage::new(memory).with_recordings(recordings),
            reference: ReferenceKit::new(second, recordings),
            norms: defaults(),
            largest_error: 0.0,
        }
    }

    fn set(&mut self, place: u8, norm: Norm) {
        self.norms[usize::from(place)] = norm;
        self.stage.set_number(place, norm);
    }

    fn tick(&mut self, notes: &[Hit]) {
        let start = self.stage.frames();
        let expected = self.reference.tick(&self.norms, notes);
        self.stage.play(
            &notes
                .iter()
                .map(|note| Hit {
                    frame: start + note.frame,
                    ..*note
                })
                .collect::<Vec<_>>(),
        );
        self.stage.tick();
        for (actual, expected) in self.stage.audio.iter().zip(&expected) {
            for (actual, expected) in actual[start..].iter().zip(expected) {
                self.largest_error = self.largest_error.max((actual - expected).abs());
            }
        }
    }

    fn check(&self) {
        let largest = largest(&self.stage.audio[0]).max(largest(&self.stage.audio[1]));
        assert!(largest > 0.0 && self.largest_error < 0.005 * largest);
    }
}

fn defaults() -> Norms {
    let mut norms = [Norm::ZERO; 128];
    for parameter in KIT.parameters() {
        norms[usize::from(parameter.number())] = parameter.default_value();
    }
    norms
}

/// Returns a random value for a number of a hit. Levels lie in the upper half of their range,
/// so that the product of two of them can be heard.
fn value(random: &mut Random, number: u8) -> Norm {
    let steps = match number {
        number::SAMPLE_LEVEL | number::TONE_LEVEL | number::LEVEL => {
            Norm::HALF.steps() + u16::try_from(random.below(16_385)).unwrap()
        }
        _ => u16::try_from(random.below(32_769)).unwrap(),
    };
    Norm::new(steps).unwrap()
}

fn data(random: &mut Random) -> [(SampleFormat, Vec<u8>); 2] {
    [(SampleFormat::ThreeBit, 192), (SampleFormat::FourBit, 256)].map(|(format, bytes)| {
        let mut data: Vec<u8> = (0..bytes * 6).map(|_| random.byte_below(256)).collect();
        for block in data.chunks_mut(bytes) {
            block[..4].copy_from_slice(&[0, 4, 40, 0]);
        }
        (format, data)
    })
}

fn recordings(data: &[(SampleFormat, Vec<u8>); 2]) -> [Recording<'_>; 2] {
    data.each_ref()
        .map(|(format, data)| Recording::new(*format, data, 30_000.0, 2900, 1).unwrap())
}

/// Every parameter reaches its kernel in each tick, for every sound.
#[test]
fn a_hit_follows_settings_that_change_in_each_tick() {
    let mut random = Random::new(77);
    let data = data(&mut random);
    let recordings = recordings(&data);
    for entry in [0, 1, 2].into_iter().chain(NOISE..=LAST) {
        for frame in [0, 13] {
            let (mut memory, mut second) = (memory(), memory());
            let mut pair = Pair::new(&mut memory, Loops::new(&mut second), &recordings);
            pair.set(16 * 3, sound(entry));
            for tick in 0..300 {
                for number in 1..=13 {
                    pair.set(16 * 3 + number, value(&mut random, number));
                }
                pair.set(PITCH, value(&mut random, PITCH));
                let notes = [Hit { frame, ..hit(0, 3) }];
                pair.tick(if tick == 0 { &notes } else { &[] });
            }
            pair.check();
        }
    }
}

/// The kit gives the same sound as the plain rules, whatever comes.
#[test]
fn random_notes_sound_as_the_plain_rules_say() {
    compare_random_notes(5, 40, shake);
}

/// The hits that start at a level of 0 decide here which one gives way.
#[test]
fn random_hits_that_swell_in_give_way_as_the_plain_rules_say() {
    compare_random_notes(6, 10, |pair, random, own| {
        shake(pair, random, own);
        let entry = [CYMBAL, COWBELL][random.below(2) as usize];
        pair.set(16 * own, sound(entry));
        pair.set(16 * own + number::TONE_LEVEL, Norm::ZERO);
        pair.set(16 * own + number::SWELL, Norm::ONE);
    });
}

/// Plays random notes in rounds in which `change` gives each hit another sound.
fn compare_random_notes(seed: u32, rounds: u8, change: impl Fn(&mut Pair<'_>, &mut Random, u8)) {
    let mut random = Random::new(seed);
    let data = data(&mut random);
    let recordings = recordings(&data);
    for round in 0..rounds {
        let (mut memory, mut second) = (memory(), memory());
        let mut pair = Pair::new(&mut memory, Loops::new(&mut second), &recordings);
        pair.stage.apply(PatchChange::Seed {
            project: random.word(),
            track: round,
        });
        pair.reference.seed = pair.stage.modulation.patch().seed();
        for own in 0..8 {
            change(&mut pair, &mut random, own);
        }
        let mut count = 0;
        let rate = 4 + random.below(60);
        for _ in 0..1500 {
            let mut notes = Vec::new();
            while random.below(rate) == 0 && notes.len() < 6 {
                count += 1;
                notes.push(Hit {
                    level: random.byte_below(129),
                    pan: i8::try_from(random.below(129)).unwrap_or(0) - 64,
                    pitch: i8::try_from(random.below(25)).unwrap() - 12,
                    offset: i8::try_from(random.below(101)).unwrap() - 50,
                    count,
                    ..hit(random.below(32) as usize, random.byte_below(9))
                });
            }
            notes.sort_by_key(|note| note.frame);
            if random.below(200) == 0 {
                let own = random.byte_below(8);
                change(&mut pair, &mut random, own);
            }
            pair.tick(&notes);
        }
        let dropped = pair.stage.report.count(Fault::DroppedNote);
        assert_eq!(dropped, pair.reference.dropped);
        pair.check();
    }
}

/// Gives a hit another sound with random values.
fn shake(pair: &mut Pair<'_>, random: &mut Random, own: u8) {
    let entry =
        [random.byte_below(3), NOISE + random.byte_below(16)][random.below(4).min(1) as usize];
    pair.set(16 * own, sound(entry));
    for number in 1..=13 {
        pair.set(16 * own + number, value(random, number));
    }
    for number in [number::DECAY, number::SAMPLE_DECAY] {
        pair.set(
            16 * own + number,
            Norm::saturating(u16::try_from(random.below(12_000)).unwrap()),
        );
    }
    pair.set(
        16 * own + number::CHOKE,
        choke(random.byte_below(9).saturating_sub(4)),
    );
}
