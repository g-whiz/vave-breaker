use vave_engine::{Recording, SampleFormat};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place, Scope,
    SlotIndex, Source,
};

use super::stage::{Hit, Stage, choke, constant, hit, memory, number, sound};
use crate::random::Random;

/// Far above what 4 hits and several ring-downs give, with room for filters that move.
const LOUDEST: f32 = 60.0;

fn random_hits(random: &mut Random, frames: u32) -> Vec<Hit> {
    let mut hits: Vec<_> = (0..60)
        .map(|count| Hit {
            level: random.byte_below(129),
            pan: [-64, 0, 64][random.below(3) as usize],
            pitch: [-64, 0, 64][random.below(3) as usize],
            offset: [-100, 0, 100][random.below(3) as usize],
            count,
            ..hit(random.below(frames) as usize, random.byte_below(9))
        })
        .collect();
    hits.sort_by_key(|hit| hit.frame);
    hits
}

fn norm(random: &mut Random) -> Norm {
    let steps = u16::try_from(random.below(32_769)).unwrap();
    [Norm::ZERO, Norm::ONE, Norm::saturating(steps)][random.below(3) as usize]
}

/// Sets every hit to a random sound with random values, most of them at an end.
fn shake(stage: &mut Stage<'_>, random: &mut Random) {
    for hit in 0..8 {
        for number in 1..14 {
            stage.set(hit, number, norm(random));
        }
        let entry = [random.byte_below(5), 65 + random.byte_below(16)][random.below(2) as usize];
        stage.set(hit, number::SAMPLE, sound(entry));
        stage.set(hit, number::CHOKE, choke(random.byte_below(5)));
    }
}

#[test]
fn every_sound_with_values_at_their_ends_is_finite() {
    const FRAMES: u32 = 12_800;
    let mut random = Random::new(31);
    let data = [SampleFormat::ThreeBit, SampleFormat::FourBit]
        .map(|format| (format, constant(format, i16::MIN, 3)));
    let recordings = data
        .each_ref()
        .map(|(format, data)| Recording::new(*format, data, 192_000.0, 1100, 1).unwrap());
    let mut memory = memory();
    for round in 0..40 {
        let mut stage = Stage::new(&mut memory).with_recordings(&recordings);
        shake(&mut stage, &mut random);
        if round % 2 == 1 {
            move_everything(&mut stage, &mut random);
        }
        stage.play(&random_hits(&mut random, FRAMES));
        for step in 0..FRAMES / 256 {
            if round % 4 > 1 {
                shake(&mut stage, &mut random);
                let limit = random.byte_below(6);
                stage.kit.limit_voices(limit, &mut stage.modulation);
            }
            stage.run((step as usize + 1) * 256);
        }
        for sample in stage.audio.iter().flatten() {
            assert!(sample.abs() < LOUDEST, "{sample} in round {round}");
        }
    }
}

fn move_everything(stage: &mut Stage<'_>, random: &mut Random) {
    let kinds = [ModulatorKind::Lfo, ModulatorKind::Random];
    for (slot, kind) in SlotIndex::all().zip(kinds.into_iter().cycle()) {
        let modulator = Modulator::new(kind, Scope::Track);
        stage.apply(PatchChange::Slot(slot, Some(modulator)));
        let rate = stage.modulation.patch().parameter(Place::Slot(slot), 1);
        stage.apply(PatchChange::Base(rate.unwrap(), Norm::ONE));
    }
    let slots: Vec<_> = SlotIndex::all().collect();
    for (place, slot) in ConnectionIndex::all().zip(slots.into_iter().cycle()) {
        let number = 16 * random.byte_below(8) + 1 + random.byte_below(13);
        let target = stage
            .modulation
            .patch()
            .parameter(Place::Instrument, number);
        let connection = Connection::new(Source::Slot(slot), target.unwrap(), Amount::ONE);
        stage.apply(PatchChange::Connection(place, Some(connection)));
    }
}
