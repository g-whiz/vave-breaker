use vave_dsp::TICK_FRAMES;
use vave_engine::{KIT, SAMPLER, SYNTHESIZER, Track};
use vave_mod::{Norm, Place};
use vave_seq::NoteSource;

use crate::{
    random::Random,
    song::{BLOCK, Material, Stage, bits},
};

const TICK: usize = TICK_FRAMES as usize;

/// Plays random notes `shift` frames later, and returns the sound from then on.
fn play(material: &mut Material, instrument: u32, seed: u32, shift: usize) -> [Vec<u32>; 2] {
    let material = material.lend();
    let modules = [&KIT, &SAMPLER, &SYNTHESIZER];
    let mut random = Random::new(seed);
    let mut stage = Stage::new(&material);
    let module = modules[usize::try_from(instrument).unwrap()];
    stage.randomize(&mut random, 0, module);
    for number in [6, 7] {
        stage.set(0, Place::Channel, number, Norm::HALF);
    }
    stage.load(0);
    let mut presses = Vec::new();
    let mut frame = shift;
    for key in 0..60_u8 {
        frame += usize::try_from(random.below(900)).unwrap();
        let number = if instrument == 2 {
            30 + random.byte_below(50)
        } else {
            random.byte_below(8)
        };
        let level = 1 + random.byte_below(128);
        presses.push((frame, key, Some((number, level))));
        let end = frame + 1 + usize::try_from(random.below(3000)).unwrap();
        presses.push((end, key, None));
    }
    presses.sort_by_key(|(frame, ..)| *frame);
    let mut track = Track::new();
    let mut sound = [Vec::new(), Vec::new()];
    for block in 0..400 {
        while let Some((frame, key, note)) = presses.first().copied()
            && frame < block * BLOCK
        {
            presses.remove(0);
            if let Some(note) = note {
                stage.press(0, frame, key, note);
            } else {
                let arrival = vave_seq::Frames::new(u32::try_from(frame).unwrap());
                let source = NoteSource::Key(key);
                stage.sequencer.note_off(source, arrival).unwrap();
            }
        }
        stage.next_block();
        track.render(&stage.input(0));
        stage.finish_block();
        for (sound, channel) in sound.iter_mut().zip(track.audio().channels()) {
            sound.extend(channel);
        }
    }
    sound.map(|channel| bits(&channel[shift..shift + 380 * BLOCK]))
}

#[test]
fn a_song_gives_the_same_bits_wherever_the_calls_divide_it() {
    let mut material = Material::new();
    for instrument in 0..3 {
        for seed in 1..=3 {
            let expected = play(&mut material, instrument, seed, 0);
            assert!(expected.iter().flatten().any(|bits| *bits << 1 != 0));
            for ticks in 1..=5 {
                let sound = play(&mut material, instrument, seed, ticks * TICK);
                assert!(
                    sound == expected,
                    "instrument {instrument}, {ticks} ticks later with the seed {seed}"
                );
            }
        }
    }
}
