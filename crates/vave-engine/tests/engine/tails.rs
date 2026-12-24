use core::f32::consts::PI;

use vave_dsp::{FadeOut, StereoGain, TICK_FRAMES, decoder::Speed, three_bit::Decoder};
use vave_engine::{Recording, SampleFormat, TickBuffer, chops::Chop, voices::Tail};

use crate::random::Random;

const SILENCE: TickBuffer = [0.0; TICK_FRAMES as usize];

/// Returns blocks whose samples all have the value `level` / 32,768.
fn constant(level: i16, blocks: usize) -> Vec<u8> {
    let mut data = vec![0; 192 * blocks];
    for block in data.as_chunks_mut::<192>().0 {
        block[..2].copy_from_slice(&level.to_le_bytes());
    }
    data
}

fn random_blocks(blocks: usize) -> Vec<u8> {
    let mut random = Random::new(5);
    let mut data = vec![0; 192 * blocks];
    data.fill_with(|| random.byte_below(256));
    for block in data.as_chunks_mut::<192>().0 {
        block[2] = random.byte_below(89);
    }
    data
}

fn recording(data: &[u8]) -> Recording<'_> {
    let samples = u32::try_from(data.len() / 192 * 505).unwrap();
    Recording::new(SampleFormat::ThreeBit, data, 44_100.0, samples, 1).unwrap()
}

/// Returns a whole recording as a chop.
fn chop(recording: u8) -> Chop {
    Chop::new(recording, 0, Chop::MAX_END).unwrap()
}

fn decoder() -> Decoder {
    Decoder::new(Speed::new(1.0).unwrap())
}

/// Returns the tail with two ticks after the end of the fade.
fn play(tail: &mut Tail, recordings: &[Recording<'_>]) -> [Vec<f32>; 2] {
    let (mut lefts, mut rights) = (Vec::new(), Vec::new());
    while lefts.len() < FadeOut::FRAMES + 2 * SILENCE.len() {
        assert_eq!(tail.is_sounding(), lefts.len() < FadeOut::FRAMES);
        let (mut left, mut right) = (SILENCE, SILENCE);
        tail.add(recordings, &mut left, &mut right);
        lefts.extend(left);
        rights.extend(right);
    }
    [lefts, rights]
}

#[test]
fn a_tail_falls_along_half_a_cosine_and_then_stays_silent() {
    let data = constant(16_384, 2);
    let recordings = [recording(&data)];
    let mut tail = Tail::new();
    tail.start(
        chop(0),
        decoder(),
        0.5,
        StereoGain::new(1.0, 0.25).fade_out(),
    );
    let [left, right] = play(&mut tail, &recordings);
    for frame in (32..=FadeOut::FRAMES).step_by(32) {
        #[expect(clippy::cast_precision_loss, reason = "a fade has few frames")]
        let share = frame as f32 / FadeOut::FRAMES as f32;
        let expected = 0.25 * 0.5 * (1.0 + (PI * share).cos());
        assert!((left[frame - 1] - expected).abs() < 1e-6, "{frame}");
        assert!((right[frame - 1] - 0.25 * expected).abs() < 1e-6, "{frame}");
    }
    assert!(left[..FadeOut::FRAMES].is_sorted_by(|a, b| a >= b));
    assert!(left[0] > 0.24);
    assert!(left[FadeOut::FRAMES..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_tail_goes_on_from_the_place_of_its_chop_in_its_own_recording() {
    let (other, data) = (constant(9000, 4), random_blocks(4));
    let recordings = [recording(&other), recording(&data)];
    let mut replaced = decoder();
    replaced.start_at(700);
    replaced.render(&data, &mut [0.0; 77]).unwrap();

    let gain = StereoGain::new(0.5, 2.0);
    let mut tail = Tail::new();
    tail.start(chop(1), replaced.clone(), 0.75, gain.fade_out());
    let [left, right] = play(&mut tail, &recordings);

    let mut fade = gain.fade_out();
    for (left, right) in left.chunks(SILENCE.len()).zip(right.chunks(SILENCE.len())) {
        let mut samples = SILENCE;
        replaced.render(&data, &mut samples).unwrap();
        let samples = samples.map(|sample| 0.75 * sample);
        let (mut expected_left, mut expected_right) = (SILENCE, SILENCE);
        fade.add(&samples, &mut expected_left, &mut expected_right);
        assert_eq!((left, right), (&expected_left[..], &expected_right[..]));
    }
}

#[test]
fn a_tail_adds_to_what_the_buffers_hold() {
    let data = constant(16_384, 2);
    let recordings = [recording(&data)];
    let gain = StereoGain::new(1.0, 1.0);
    let mut tail = Tail::new();
    tail.start(chop(0), decoder(), 1.0, gain.fade_out());
    let mut other = tail.clone();
    let (mut left, mut right) = (SILENCE.map(|_| 2.0), SILENCE);
    tail.add(&recordings, &mut left, &mut right);
    let mut silent = [SILENCE; 2];
    let [first, second] = &mut silent;
    other.add(&recordings, first, second);
    assert_eq!(left, first.map(|sample| 2.0 + sample));
    assert_eq!(right, *second);
}

#[test]
fn a_tail_without_its_recording_falls_silent() {
    let mut tail = Tail::new();
    let gain = StereoGain::new(1.0, 1.0);
    tail.start(chop(3), decoder(), 1.0, gain.fade_out());
    let (mut left, mut right) = (SILENCE, SILENCE);
    tail.add(&[], &mut left, &mut right);
    assert!(!tail.is_sounding());
    assert_eq!((left, right), (SILENCE, SILENCE));
}

#[test]
fn a_tail_stops_at_the_end_of_its_recording() {
    let data = constant(16_384, 1);
    let recordings = [Recording::new(SampleFormat::ThreeBit, &data, 44_100.0, 40, 1).unwrap()];
    let mut tail = Tail::new();
    tail.start(
        chop(0),
        decoder(),
        1.0,
        StereoGain::new(1.0, 1.0).fade_out(),
    );
    let [left, _] = play(&mut tail, &recordings);
    assert!(left[..40].iter().all(|sample| *sample > 0.4));
    assert!(left[40..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_tail_stops_at_the_end_of_its_chop() {
    let data = constant(16_384, 2);
    let recordings = [recording(&data)];
    let mut tail = Tail::new();
    let chop = Chop::new(0, 0, 256).unwrap();
    let mut fast = Decoder::new(Speed::new(2.0).unwrap());
    fast.start_at(56);
    let fade = StereoGain::new(1.0, 1.0).fade_out();
    tail.start(chop, fast, 1.0, fade);
    let [left, _] = play(&mut tail, &recordings);
    assert!(left[..100].iter().all(|sample| *sample > 0.2));
    assert!(left[100..].iter().all(|sample| *sample == 0.0));
}
