use vave_dsp::{SAMPLE_RATE, decoder::Speed, three_bit::Decoder};
use vave_engine::{
    Recording, SampleFormat,
    waveform::{Column, Waveform},
};

use crate::random::Random;

const BLOCKS: usize = 230;
const SAMPLES: u32 = 505 * 230 - 100;

fn random_blocks() -> Vec<u8> {
    let mut random = Random::new(8);
    let mut data = vec![0; 192 * BLOCKS];
    data.fill_with(|| random.byte_below(256));
    for block in data.as_chunks_mut::<192>().0 {
        block[2] = random.byte_below(60);
    }
    data
}

fn recording(data: &[u8]) -> Recording<'_> {
    Recording::new(SampleFormat::ThreeBit, data, SAMPLE_RATE, SAMPLES, 1).unwrap()
}

/// Returns all samples as the decoder of the sampler plays them, in 16 bits.
fn played(recording: &Recording<'_>) -> Vec<i16> {
    let mut output = vec![0.0; usize::try_from(SAMPLES).unwrap()];
    let mut decoder = Decoder::new(Speed::new(1.0).unwrap());
    recording
        .render_three_bit(&mut decoder, &mut output)
        .unwrap();
    #[expect(clippy::cast_possible_truncation, reason = "a sample has 16 bits")]
    let samples = output.iter().map(|sample| (sample * 32_768.0) as i16);
    samples.collect()
}

/// Returns the finished columns and the number of blocks that they took.
fn picture(recording: &Recording<'_>, start: u32, end: u32, count: usize) -> (Vec<Column>, u32) {
    let mut columns = vec![Column::EMPTY; count];
    let mut waveform = Waveform::new(start, end, &mut columns);
    let mut blocks = 1;
    while waveform.add_block(recording, &mut columns) {
        blocks += 1;
    }
    (columns, blocks)
}

#[test]
fn each_column_holds_the_lowest_and_the_highest_of_its_samples() {
    let data = random_blocks();
    let recording = recording(&data);
    let samples = played(&recording);
    for (start, end, count) in [
        (0, SAMPLES, 240),
        (0, SAMPLES, 56),
        (12_345, 23_456, 240),
        (504, 1011, 56),
        (505, 745, 240),
        (1009, 1250, 240),
        (70_000, 70_000 + 480, 240),
        (3, SAMPLES, 1),
        (SAMPLES - 240, SAMPLES, 240),
    ] {
        let (columns, blocks) = picture(&recording, start, end, count);
        assert_eq!(blocks, (end - 1) / 505 - start / 505 + 1);
        let part = &samples[usize::try_from(start).unwrap()..usize::try_from(end).unwrap()];
        for (place, column) in columns.iter().enumerate() {
            let place_of = |number: usize| part.len() * number / count;
            let samples = &part[place_of(place)..place_of(place + 1)];
            let [lowest, highest] = [samples.iter().min(), samples.iter().max()]
                .map(|sample| i8::try_from(*sample.unwrap() >> 8).unwrap());
            assert_eq!(column.range(), Some((lowest, highest)), "{start} {place}");
        }
    }
}

#[test]
fn the_closest_view_has_one_sample_for_each_column() {
    let data = random_blocks();
    let recording = recording(&data);
    let expected = picture(&recording, 700, 940, 240);
    for end in [0, 700, 701, 939, 940] {
        assert_eq!(picture(&recording, 700, end, 240), expected);
    }
}

#[test]
fn columns_after_the_end_of_the_recording_stay_empty() {
    let data = random_blocks();
    let recording = recording(&data);
    let (columns, _) = picture(&recording, SAMPLES - 100, SAMPLES + 140, 240);
    for (place, column) in columns.iter().enumerate() {
        assert_eq!(column.range().is_some(), place < 100, "{place}");
    }
    for start in [SAMPLES, SAMPLES + 5000, u32::MAX] {
        let (columns, blocks) = picture(&recording, start, u32::MAX, 56);
        assert!(columns.iter().all(|column| *column == Column::EMPTY));
        assert_eq!(blocks, 1);
    }
}

#[test]
fn a_picture_past_the_end_of_a_recording_is_done_after_its_last_block() {
    let data = random_blocks();
    let recording = Recording::new(SampleFormat::ThreeBit, &data, SAMPLE_RATE, 505 * 230, 1);
    let (columns, blocks) = picture(&recording.unwrap(), 505 * 229, 505 * 231, 2);
    assert_eq!(blocks, 1);
    assert!(columns[0].range().is_some() && columns[1].range().is_none());
}

#[test]
fn a_recording_of_4_bits_and_a_picture_without_columns_end_at_once() {
    let four_bit = Recording::new(SampleFormat::FourBit, &[0; 256], SAMPLE_RATE, 505, 1).unwrap();
    assert_eq!(picture(&four_bit, 0, 505, 3), (vec![Column::EMPTY; 3], 1));
    let data = random_blocks();
    assert_eq!(picture(&recording(&data), 0, SAMPLES, 0).1, 1);
}
