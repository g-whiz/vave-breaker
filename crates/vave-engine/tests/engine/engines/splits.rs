use std::thread;

use vave_dsp::TICK_FRAMES;
use vave_engine::{
    Engine, KIT, SAMPLER, SYNTHESIZER, StereoBlock, Track,
    mixer::{MixerChange, Performance},
};
use vave_mod::{Norm, PatchChange, Place, Scope, SlotIndex};
use vave_seq::{ClipIndex, Command, Launch, TRACKS};

use crate::{
    random::Random,
    song::{BLOCK, Effects, Material, Stage, bits, random_song, render, track},
};

fn block_bits(block: &StereoBlock) -> Vec<u32> {
    bits(block.left().iter().chain(block.right()))
}

/// Does in some blocks what a performer does: a throw, a solo, and another clip.
fn perform(stage: &mut Stage<'_>, performance: &mut Performance, block: usize) {
    match block % 97 {
        10 => *performance = performance.with_delay_throw(track(0), true),
        20 => *performance = performance.with_reverb_throw(track(2), true),
        40 => *performance = performance.with_solo(track(1), true),
        44 => *performance = Performance::NONE,
        60 => {
            let clip = ClipIndex::new(1).unwrap();
            let launch = Command::Launch(track(block % TRACKS), Launch::Start(clip));
            stage.sequencer.command(launch);
        }
        _ => {}
    }
}

/// Renders random songs once in the usual way and once with `render_split`, which gets the
/// number of the block, and compares every block.
fn compare(
    blocks: usize,
    render_split: impl Fn(usize, &mut Engine, &Stage<'_>, &mut Effects, &Performance) -> StereoBlock,
) {
    let mut material = Material::new();
    let material = material.lend();
    for seed in 1..=2 {
        let (mut stage, mut other) = (random_song(&material, seed), random_song(&material, seed));
        let mut engines = [Box::new(Engine::new()), Box::new(Engine::new())];
        let [engine, split_engine] = &mut engines;
        let (mut effects, mut split_effects) = (Effects::new(), Effects::new());
        let mut performance = Performance::NONE;
        let mut is_heard = false;
        for block in 0..blocks {
            perform(&mut stage, &mut performance, block);
            perform(&mut other, &mut performance, block);
            let expected = render(engine, &mut stage, &mut effects, &performance);
            other.next_block();
            let sound = render_split(
                block,
                split_engine,
                &other,
                &mut split_effects,
                &performance,
            );
            other.finish_block();
            assert!(
                block_bits(&sound) == block_bits(&expected),
                "block {block} with the seed {seed}"
            );
            is_heard |= expected.left().iter().any(|sample| sample.abs() > 0.01);
        }
        assert!(is_heard);
    }
}

/// Returns the order with a number below 24.
fn order(mut number: usize) -> [usize; TRACKS] {
    let mut rest: Vec<usize> = (0..TRACKS).collect();
    [4, 3, 2, 1].map(|count| {
        let choice = rest.remove(number % count);
        number /= count;
        choice
    })
}

#[test]
fn every_order_of_the_tracks_and_of_the_effects_gives_the_same_bits() {
    let mut orders: Vec<_> = (0..24).map(order).collect();
    orders.sort_unstable();
    orders.dedup();
    assert_eq!(orders.len(), 24);
    compare(48 * 12, |block, engine, stage, effects, performance| {
        let (tracks, mixer) = engine.split();
        for number in order(block / 2) {
            tracks[number].render(&stage.input(number));
        }
        let (sum, delay, reverb, master) = mixer.split();
        sum.run(tracks.each_ref().map(Track::audio), performance);
        let (delay_line, reverb_line) = effects.split();
        if block % 2 == 0 {
            delay.run(sum.delay(), &stage.events, delay_line);
            reverb.run(sum.reverb(), reverb_line);
        } else {
            reverb.run(sum.reverb(), reverb_line);
            delay.run(sum.delay(), &stage.events, delay_line);
        }
        let mut output = StereoBlock::SILENT;
        master.run(sum.dry(), delay.output(), reverb.output(), &mut output);
        output
    });
}

/// Each block uses another one of the 16 divisions of the tracks, and copies what goes from
/// one thread to the other.
#[test]
fn every_division_between_two_cores_gives_the_same_bits() {
    compare(16 * 24, |block, engine, stage, effects, performance| {
        let (tracks, mixer) = engine.split();
        let inputs: Vec<_> = (0..TRACKS).map(|number| stage.input(number)).collect();
        let (mut here, mut there) = (Vec::new(), Vec::new());
        for (number, (track, input)) in tracks.iter_mut().zip(&inputs).enumerate() {
            if block >> number & 1 == 0 {
                here.push((number, track, input));
            } else {
                there.push((number, track, input));
            }
        }
        let run = |tracks: Vec<(usize, &mut Track, &_)>| {
            let audio = tracks.into_iter().map(|(number, track, input)| {
                track.render(input);
                (number, track.audio().clone())
            });
            audio.collect::<Vec<_>>()
        };
        let mut audio = thread::scope(|scope| {
            let other = scope.spawn(|| run(there));
            let mut audio = run(here);
            audio.extend(other.join().unwrap());
            audio
        });
        audio.sort_by_key(|(number, _)| *number);
        let (sum, delay, reverb, master) = mixer.split();
        sum.run(core::array::from_fn(|number| &audio[number].1), performance);
        let (delay_line, reverb_line) = effects.split();
        let (delay_input, reverb_input) = (sum.delay().clone(), sum.reverb().clone());
        thread::scope(|scope| {
            scope.spawn(|| delay.run(&delay_input, &stage.events, delay_line));
            reverb.run(&reverb_input, reverb_line);
        });
        let (delay, reverb) = (delay.output().clone(), reverb.output().clone());
        let mut output = StereoBlock::SILENT;
        master.run(sum.dry(), &delay, &reverb, &mut output);
        output
    });
}

/// Plays random notes on four tracks from `shift` frames after the start, and returns the
/// mix from there.
///
/// It leaves out what moves with the time since the start and not with the notes: the echoes
/// of the reverb, and the modulators that all voices share.
fn play(material: &mut Material, seed: u32, shift: usize) -> Vec<u32> {
    let material = material.lend();
    let mut random = Random::new(seed);
    let mut stage = Stage::new(&material);
    for (number, module) in [&KIT, &SAMPLER, &SYNTHESIZER, &SYNTHESIZER]
        .into_iter()
        .enumerate()
    {
        stage.randomize(&mut random, number, module);
        for send in [6, 7] {
            stage.set(number, Place::Channel, send, Norm::saturating(25_000));
        }
        for slot in SlotIndex::all() {
            let modulator = stage.patches[number].slot(slot);
            if modulator.is_some_and(|modulator| modulator.scope() == Scope::Track) {
                stage.change(number, PatchChange::Slot(slot, None));
            }
        }
        stage.load(number);
    }
    let mut frame = 40 * BLOCK + shift;
    let mut presses = Vec::new();
    for key in 0..40 {
        frame += usize::try_from(random.below(500)).unwrap();
        let number = usize::from(random.byte_below(4));
        let note = if number < 2 {
            random.byte_below(8)
        } else {
            30 + random.byte_below(50)
        };
        presses.push((number, frame, key, (note, 1 + random.byte_below(128))));
    }
    let (mut engine, mut effects) = (Box::new(Engine::new()), Effects::new());
    let no_reverb = MixerChange::new(5, Norm::ZERO);
    engine.split().1.apply(no_reverb).unwrap();
    engine
        .split()
        .1
        .apply(MixerChange::new(3, Norm::ZERO))
        .unwrap();
    let mut sound = Vec::new();
    for block in 0..200 {
        for (number, frame, key, note) in presses.iter().copied() {
            if frame / BLOCK + 1 == block {
                stage.press(number, frame, key, note);
            }
        }
        let output = render(&mut engine, &mut stage, &mut effects, &Performance::NONE);
        for (left, right) in output.left().iter().zip(output.right()) {
            sound.extend([left.to_bits(), right.to_bits()]);
        }
    }
    sound[2 * (40 * BLOCK + shift)..][..2 * 150 * BLOCK].to_vec()
}

#[test]
fn a_mix_gives_the_same_bits_wherever_the_calls_divide_it() {
    let mut material = Material::new();
    for seed in 1..=3 {
        let expected = play(&mut material, seed, 0);
        assert!(
            expected
                .iter()
                .any(|bits| f32::from_bits(*bits).abs() > 0.01)
        );
        for ticks in 1..=5 {
            let shift = ticks * usize::from(TICK_FRAMES);
            let sound = play(&mut material, seed, shift);
            assert!(
                sound == expected,
                "{ticks} ticks later with the seed {seed}"
            );
        }
    }
}
