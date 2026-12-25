use vave_dsp::limiter::Limiter;
use vave_engine::{
    DISTORTION, Engine, FILTER, Fault, KIT, MIXER, SAMPLER, SYNTHESIZER, StereoBlock,
    check_instruments,
    mixer::{MixerChange, Performance},
};
use vave_mod::{InsertIndex, ModuleDescriptor, Norm, PatchChange, Place};
use vave_seq::{Command, TRACKS, Tempo};

use crate::{
    random::Random,
    song::{Effects, Material, bits, random_song, render, track},
};

fn is_within_the_ceiling(block: &StereoBlock) -> bool {
    let samples = block.left().iter().chain(block.right());
    samples
        .into_iter()
        .all(|sample| sample.abs() <= Limiter::CEILING)
}

fn norm(random: &mut Random) -> Norm {
    Norm::saturating(u16::try_from(random.below(32_769)).unwrap())
}

/// Changes modules, values, the mixer, and the tempo of a random song, some of them in each
/// block.
fn play_with_changes(seed: u32, blocks: usize) {
    let mut material = Material::new();
    let material = material.lend();
    let mut random = Random::new(100 + seed);
    let mut stage = random_song(&material, seed);
    let (mut engine, mut effects) = (Box::new(Engine::new()), Effects::new());
    let mut kinds = [&KIT, &SAMPLER, &SYNTHESIZER, &SYNTHESIZER];
    for block in 0..blocks {
        let number = usize::try_from(random.below(4)).unwrap();
        if block % 60 == 59 {
            let module = [&KIT, &SAMPLER, &SYNTHESIZER][random.below(3) as usize];
            let previous = core::mem::replace(&mut kinds[number], module);
            if check_instruments(kinds.map(|module| Some(module.kind()))).is_err() {
                kinds[number] = previous;
            }
            stage.randomize(&mut random, number, kinds[number]);
            stage.load(number);
        }
        let place = [Place::Instrument, Place::Channel][random.below(2) as usize];
        let parameters: Vec<_> = stage.patches[number].parameters(place).collect();
        let choice = random.below(u32::try_from(parameters.len()).unwrap());
        let (_, parameter) = parameters[choice as usize];
        let value = norm(&mut random);
        stage.change(number, PatchChange::Base(parameter, value));
        if block % 7 == 0 {
            let insert = Place::Insert(InsertIndex::new(random.byte_below(3)).unwrap());
            let module = [None, Some(&FILTER), Some(&DISTORTION)][random.below(3) as usize];
            stage.change(number, PatchChange::Module(insert, module));
            if module.is_some() {
                stage.set(number, insert, 1, norm(&mut random));
                stage.set(number, insert, 2, norm(&mut random));
            }
        }
        if block % 50 == 0 {
            let tempo = Tempo::new(u16::try_from(2000 + random.below(28_000)).unwrap()).unwrap();
            stage.sequencer.command(Command::Tempo(tempo));
        }
        let count = u32::try_from(MIXER.parameters().len()).unwrap();
        let descriptor = MIXER.parameters()[random.below(count) as usize];
        let change = MixerChange::new(descriptor.number(), norm(&mut random));
        engine.split().1.apply(change).unwrap();
        let output = render(&mut engine, &mut stage, &mut effects, &Performance::NONE);
        assert!(is_within_the_ceiling(&output), "block {block}");
    }
    for track in engine.split().0 {
        let report = track.report();
        assert_eq!(report.count(Fault::BrokenBlock), 0);
        assert_eq!(report.count(Fault::RefusedChange), 0);
        assert_eq!(report.count(Fault::UnknownModule), 0);
    }
}

#[test]
fn random_changes_in_every_block_keep_the_output_within_the_ceiling() {
    for seed in 1..=4 {
        play_with_changes(seed, 1500);
    }
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn a_minute_of_random_changes_keeps_the_output_within_the_ceiling() {
    for seed in 11..=13 {
        play_with_changes(seed, 60 * 345);
    }
}

#[test]
fn an_empty_engine_is_exactly_silent() {
    let mut material = Material::new();
    let material = material.lend();
    let mut stage = crate::song::Stage::new(&material);
    let (mut engine, mut effects) = (Box::new(Engine::new()), Effects::new());
    stage.press(1, 0, 0, (60, 128));
    for _ in 0..50 {
        let output = render(&mut engine, &mut stage, &mut effects, &Performance::NONE);
        assert!(
            bits(output.left().iter().chain(output.right()))
                .iter()
                .all(|bits| bits << 1 == 0)
        );
    }
}

#[test]
fn every_note_ends_after_all_are_released() {
    let mut material = Material::new();
    let material = material.lend();
    let modules: [&'static ModuleDescriptor; TRACKS] = [&KIT, &SAMPLER, &SYNTHESIZER, &SYNTHESIZER];
    let mut stage = crate::song::Stage::new(&material);
    for (number, module) in modules.into_iter().enumerate() {
        stage.equip(number, module);
        stage.load(number);
        for key in 0..4 {
            let note = if number < 2 { key } else { 50 + key };
            stage.press(number, 0, key + 10 * track(number).number(), (note, 128));
        }
    }
    let (mut engine, mut effects) = (Box::new(Engine::new()), Effects::new());
    let is_silent = |engine: &mut Engine| {
        engine
            .split()
            .0
            .each_ref()
            .map(|track| track.report().peaks().iter().all(|peak| *peak == 0.0))
    };
    for _ in 0..20 {
        render(&mut engine, &mut stage, &mut effects, &Performance::NONE);
    }
    assert_eq!(is_silent(&mut engine), [false; TRACKS]);
    for number in 0..TRACKS {
        stage.sequencer.release_all(track(number));
    }
    for _ in 0..345 * 8 {
        render(&mut engine, &mut stage, &mut effects, &Performance::NONE);
    }
    assert_eq!(is_silent(&mut engine), [true; TRACKS]);
}
