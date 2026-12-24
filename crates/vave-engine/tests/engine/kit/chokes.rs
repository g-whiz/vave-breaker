use vave_engine::{Fault, voices::Placement};

use super::stage::{
    CLOSED_HAT, CYMBAL, Hit, OPEN_HAT, Stage, choke, decay, hit, largest, memory, number, render,
};

const FRAMES: usize = 6400;

/// Sets hit 0 to a long tone, hit 1 to a silent one, and hit 2 to another long tone.
fn tones(groups: [u8; 3]) -> impl Fn(&mut Stage<'_>) {
    move |stage| {
        for (hit, group) in (0..).zip(groups) {
            stage.set(hit, number::CHOKE, choke(group));
            stage.set(hit, number::DECAY, decay(4.0));
        }
        stage.set(1, number::TONE_LEVEL, vave_mod::Norm::ZERO);
    }
}

fn play(groups: [u8; 3], hits: &[Hit]) -> Vec<f32> {
    let [left, _] = render(tones(groups), hits, FRAMES);
    left
}

#[test]
fn a_hit_ends_the_others_of_its_group_only() {
    let hits = [hit(0, 0), hit(3203, 1)];
    let alone = play([1, 1, 0], &hits[..1]);
    let choked = play([1, 1, 0], &hits);
    assert_eq!(choked[..3200], alone[..3200]);
    assert_eq!(largest(&choked[3200 + 1280..]), 0.0);
    for groups in [[0, 0, 0], [1, 2, 0], [0, 1, 0], [1, 0, 0]] {
        assert_eq!(play(groups, &hits), play(groups, &hits[..1]), "{groups:?}");
    }
    let hits = [hit(0, 0), hit(0, 2), hit(3203, 1)];
    let others = play([1, 1, 3], &hits);
    let rest = play([1, 1, 3], &[hit(0, 2)]);
    assert_eq!(others[4480..], rest[4480..]);
}

#[test]
fn a_choked_hit_ends_like_a_replaced_one() {
    for frame in [32, 64, 3211] {
        let choked = play([1, 1, 0], &[hit(0, 0), hit(frame, 1)]);
        let mut again = hit(frame, 0);
        again.level = 1;
        let replaced = play([1, 1, 0], &[hit(0, 0), again]);
        for (choked, replaced) in choked.iter().zip(&replaced) {
            assert!((choked - replaced).abs() < 0.000_1);
        }
    }
}

#[test]
fn the_later_of_two_hits_in_one_tick_stays() {
    for (first, second) in [(0, 0), (3, 17)] {
        let both = play([2, 0, 2], &[hit(first, 0), hit(second, 2)]);
        assert_eq!(both, play([2, 0, 2], &[hit(second, 2)]));
        let both = play([2, 0, 2], &[hit(first, 2), hit(second, 0)]);
        assert_eq!(both, play([2, 0, 2], &[hit(second, 0)]));
    }
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    tones([2, 0, 2])(&mut stage);
    stage.play(&[hit(0, 0), hit(17, 2), hit(640, 0)]);
    stage.run(FRAMES);
    assert_eq!(stage.report.count(Fault::DroppedNote), 1);
}

#[test]
fn a_dropped_note_chokes_nothing() {
    let mut silent = hit(3200, 1);
    silent.level = 0;
    let expected = play([1, 1, 0], &[hit(0, 0)]);
    assert_eq!(play([1, 1, 0], &[hit(0, 0), silent]), expected);
    assert_eq!(play([1, 1, 0], &[hit(0, 0), hit(3200, 8)]), expected);
}

#[test]
fn a_choked_hit_frees_its_voice() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    for number in 0..5 {
        stage.set(number, number::CHOKE, choke(1));
        stage.set(number, number::DECAY, decay(4.0));
        stage.play(&[hit(64 * usize::from(number), number)]);
    }
    stage.run(FRAMES);
    for placement in &stage.placements {
        assert!(matches!(placement, Placement::Started { voice, .. } if voice.number() < 2));
    }
}

#[test]
fn a_closed_hat_ends_an_open_one_and_not_a_cymbal() {
    let set_up = |stage: &mut Stage<'_>| {
        for (hit, entry, group) in [(0, OPEN_HAT, 1), (1, CLOSED_HAT, 1), (2, CYMBAL, 0)] {
            stage.select(hit, entry);
            stage.set(hit, number::CHOKE, choke(group));
        }
    };
    let play = |hits: &[Hit]| {
        let [left, _] = render(set_up, hits, 30_000);
        largest(&left[16_000..])
    };
    let open = play(&[hit(0, 0)]);
    let closed = play(&[hit(0, 0), hit(5000, 1)]);
    let cymbal = play(&[hit(0, 2), hit(5000, 1)]);
    assert!(
        open > 10.0 * closed && cymbal > 10.0 * closed,
        "{open} {closed} {cymbal}"
    );
}
