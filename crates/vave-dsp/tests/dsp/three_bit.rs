use audio_codec_algorithms::decode_adpcm_ima_ms;
use vave_dsp::{
    decoder::{DecodeError, Speed},
    three_bit::{BLOCK_SAMPLES, Decoder, Samples},
};

use crate::support::{
    random::Random, splits::assert_splits_change_nothing, stability::assert_stays_finite,
};

/// Returns blocks of random codes, whose headers together hold every step index.
fn random_blocks(blocks: usize) -> Vec<u8> {
    let mut random = Random::new(22);
    let mut data = vec![0; blocks * 192];
    data.fill_with(|| random.word().to_le_bytes()[3]);
    for (place, block) in data.as_chunks_mut::<192>().0.iter_mut().enumerate() {
        block[2] = u8::try_from(place % 89).unwrap();
    }
    data
}

fn decoder(speed: f32) -> Decoder {
    Decoder::new(Speed::new(speed).unwrap())
}

fn render(decoder: &mut Decoder, data: &[u8], frames: usize) -> Vec<f32> {
    let mut output = vec![9.0; frames];
    for part in output.chunks_mut(128) {
        decoder.render(data, part).unwrap();
    }
    output
}

/// Returns the 8 codes of a group of 3 bytes as codes of 4 bits.
fn four_bit_codes([low, middle, high]: [u8; 3]) -> [u8; 8] {
    let group = u32::from_le_bytes([low, middle, high, 0]);
    core::array::from_fn(|place| u8::try_from(group >> (3 * place) & 7).unwrap() << 1)
}

/// Rewrites the blocks in the 4-bit format and decodes them with a decoder that this
/// project did not write.
fn reference(data: &[u8]) -> Vec<f32> {
    let blocks = data.as_chunks::<192>().0.iter().flat_map(|block| {
        let [low, high, index, groups @ ..] = block;
        let codes = groups.as_chunks::<3>().0.iter().flat_map(|group| {
            let codes = four_bit_codes(*group);
            let pairs = codes.as_chunks::<2>().0.iter();
            pairs
                .map(|[first, second]| first | (second << 4))
                .collect::<Vec<u8>>()
        });
        let block: Vec<u8> = [*low, *high, *index, 0].into_iter().chain(codes).collect();
        let mut samples = [0; 505];
        decode_adpcm_ima_ms(&block, false, &mut samples).unwrap();
        samples
    });
    blocks.map(|sample| f32::from(sample) / 32_768.0).collect()
}

#[test]
fn the_first_code_is_in_the_lowest_bits() {
    let codes = four_bit_codes([0b1000_1000, 0b1100_0110, 0b1111_1010]);
    assert_eq!(codes, [0, 2, 4, 6, 8, 10, 12, 14]);

    let mut data = [0; 192];
    data[..4].copy_from_slice(&[0xe8, 0x03, 20, 0b0011_1011]);
    let decoded = render(&mut decoder(1.0), &data, 4).into_iter();
    let samples: Vec<f32> = decoded.map(|sample| sample * 32_768.0).collect();
    assert_eq!(samples, [1000.0, 1081.0, 938.0, 957.0]);
}

#[test]
fn a_decoder_agrees_with_the_reference_decoder() {
    let data = random_blocks(200);
    let expected = reference(&data);
    assert_eq!(render(&mut decoder(1.0), &data, expected.len()), expected);
}

#[test]
fn the_state_is_small() {
    assert!(size_of::<Decoder>() <= 32, "{}", size_of::<Decoder>());
}

#[test]
fn a_start_at_any_sample_continues_like_the_whole_recording() {
    let data = random_blocks(3);
    let expected = reference(&data);
    let mut decoder = decoder(1.0);
    for start in 0..expected.len() {
        decoder.start_at(u32::try_from(start).unwrap());
        let frames = (expected.len() - start).min(20);
        let output = render(&mut decoder, &data, frames);
        assert_eq!(output, expected[start..start + frames], "from {start}");

        decoder.start_at(u32::try_from(start % 505).unwrap());
        let output = render(&mut decoder, &data[start / 505 * 192..], frames);
        assert_eq!(output, expected[start..start + frames], "block of {start}");
    }
}

#[test]
fn other_speeds_interpolate_in_a_straight_line() {
    let data = random_blocks(9);
    let mut samples = reference(&data);
    samples.push(0.0);
    for speed in [0.015_625, 0.3, 0.75, 1.5, 3.9, 4.0] {
        let mut place = 0.0_f64;
        for (frame, sample) in render(&mut decoder(speed), &data, 1000).iter().enumerate() {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "the place is below 4,000"
            )]
            let whole = place as usize;
            let (a, b) = (f64::from(samples[whole]), f64::from(samples[whole + 1]));
            let expected = a + (b - a) * place.fract();
            let error = (f64::from(*sample) - expected).abs();
            assert!(error < 2e-4, "frame {frame} at speed {speed}: {error}");
            place += f64::from(speed);
        }
    }
}

#[test]
fn a_new_speed_goes_on_from_the_current_place() {
    let data = random_blocks(2);
    let expected = reference(&data);
    let mut decoder = decoder(2.0);
    render(&mut decoder, &data, 100);
    decoder.set(Speed::new(1.0).unwrap());
    assert_eq!(render(&mut decoder, &data, 400), expected[200..600]);
}

#[test]
fn the_end_of_the_data_is_followed_by_silence() {
    let data = random_blocks(1);
    let expected = reference(&data);
    let mut voice = decoder(1.0);
    let output = render(&mut voice, &data, 2000);
    assert_eq!(output[..505], expected);
    assert_eq!(output[505..], [0.0; 1495]);
    for start in [505, 506, 100_000, u32::MAX] {
        voice.start_at(start);
        assert_eq!(render(&mut voice, &data, 300), [0.0; 300], "from {start}");
    }
    assert_eq!(render(&mut decoder(4.0), &[], 300), [0.0; 300]);
}

#[test]
fn a_split_changes_nothing() {
    let data = random_blocks(80);
    for speed in [0.7, 3.9] {
        assert_splits_change_nothing(|| {
            let mut decoder = decoder(speed);
            decoder.start_at(777);
            let data = &data;
            move |left: &mut [f32], _: &mut [f32]| decoder.render(data, left).unwrap()
        });
    }
}

#[test]
fn truncated_data_is_refused() {
    let data = random_blocks(2);
    for length in (1..384).filter(|length| length % 192 != 0) {
        let mut output = [9.0; 128];
        let result = decoder(1.0).render(&data[..length], &mut output);
        assert_eq!(result, Err(DecodeError::Truncated), "{length} bytes");
        assert_eq!(output, [0.0; 128]);
    }
}

#[test]
fn a_step_index_above_88_is_refused_when_playback_reaches_it() {
    let mut data = random_blocks(3);
    let expected = reference(&data);
    for index in 89..=u8::MAX {
        data[194] = index;
        let mut decoder = decoder(1.0);
        let mut output = [9.0; 600];
        let result = decoder.render(&data, &mut output);
        assert_eq!(result, Err(DecodeError::StepIndex), "index {index}");
        assert_eq!(output[..504], expected[..504]);
        assert_eq!(output[504..], [0.0; 96]);

        let result = decoder.render(&data, &mut output);
        assert_eq!(result, Err(DecodeError::StepIndex), "index {index}");
        assert_eq!(output, [0.0; 600]);

        decoder.start_at(1010);
        assert_eq!(render(&mut decoder, &data, 505), expected[1010..]);
    }
}

#[test]
fn checked_data_always_gives_a_sound_within_full_scale() {
    let mut random = Random::new(33);
    let mut voice = decoder(1.0);
    let (mut errors, mut sounds) = (0, 0);
    for _ in 0..20_000 {
        let length = usize::try_from(random.word() >> 21).unwrap();
        let length = if random.word() >> 30 == 0 {
            length
        } else {
            length / 192 * 192
        };
        let mut data = vec![0; length];
        data.fill_with(|| random.word().to_le_bytes()[3]);
        if random.word() >> 31 == 0 {
            voice.start_at(random.word() >> 19);
        }
        voice.set(Speed::new(random.between(0.015_625, 4.0)).unwrap());
        let mut output = [9.0; 128];
        let result = voice.render(&data, &mut output);
        assert!(output.iter().all(|sample| (-1.0..=1.0).contains(sample)));
        let count = u32::try_from(data.len() / 192 * 505).unwrap();
        assert!(result.is_ok() || Samples::new(&data, count).is_err());
        if result.is_ok() {
            sounds += 1;
        } else {
            errors += 1;
        }
    }
    assert!(errors > 1000 && sounds > 1000, "{errors} and {sounds}");
}

#[test]
fn a_long_run_with_jumping_speeds_stays_finite() {
    let data = random_blocks(89);
    let mut decoder = decoder(1.0);
    assert_stays_finite(|random, left, _| {
        if random.word() >> 26 == 0 {
            decoder.start_at(random.word() >> 16);
        }
        decoder.set(Speed::new(random.between(0.015_625, 4.0)).unwrap());
        decoder.render(&data, left).unwrap();
    });
}

#[test]
fn samples_end_anywhere_in_their_last_block() {
    let data = random_blocks(3);
    for (blocks, allowed) in [(1, 1..=505), (2, 506..=1010), (3, 1011..=1515)] {
        for count in 0..=1516 {
            let result = Samples::new(&data[..192 * blocks], count);
            let expected = (!allowed.contains(&count)).then_some(DecodeError::Count);
            assert_eq!(result.err(), expected, "{count} in {blocks} blocks");
        }
    }
    assert!(Samples::new(&[], 0).is_ok());
    assert_eq!(Samples::new(&[], 1).err(), Some(DecodeError::Count));
}

#[test]
fn samples_have_none_of_the_faults_that_stop_a_decoder() {
    let data = random_blocks(89);
    for length in [1, 191, 193, data.len() - 1] {
        let error = Samples::new(&data[..length], 505).err();
        assert_eq!(error, Some(DecodeError::Truncated));
    }
    for block in [0, 44, 88] {
        for index in [89, 255] {
            let mut damaged = data.clone();
            damaged[192 * block + 2] = index;
            let error = Samples::new(&damaged, 89 * 505).err();
            assert_eq!(error, Some(DecodeError::StepIndex));
        }
    }
}

/// Returns the first `count` samples of `data`, which can hold further blocks.
fn first_samples(data: &[u8], count: u32) -> Samples<'_> {
    let blocks = usize::try_from(count.div_ceil(505)).unwrap();
    Samples::new(&data[..192 * blocks], count).unwrap()
}

#[test]
fn the_last_sample_is_followed_by_silence_wherever_it_is() {
    let data = random_blocks(3);
    let samples = reference(&data);
    for kept in 0..=samples.len() {
        let mut expected = samples[..kept].to_vec();
        expected.resize(samples.len() + 600, 0.0);
        let recording = first_samples(&data, u32::try_from(kept).unwrap());
        for frames in [1, 7, 128, expected.len()] {
            let mut voice = decoder(1.0);
            let start = kept.saturating_sub(300);
            voice.start_at(u32::try_from(start).unwrap());
            for expected in expected[start..].chunks(frames) {
                let mut output = vec![9.0; expected.len()];
                voice.render_samples(&recording, &mut output).unwrap();
                assert_eq!(output, expected, "{frames} frames up to {kept}");
            }
        }
    }
}

#[test]
fn every_speed_reaches_the_same_last_sample() {
    let data = random_blocks(3);
    let samples = reference(&data);
    for count in [1_u16, 2, 300, 301, 505, 506, 507, 1010, 1400] {
        let last = f32::from(count - 1);
        let recording = first_samples(&data, count.into());
        for speed in [0.015_625_f32, 0.25, 0.75, 1.5, 4.0] {
            let mut voice = decoder(speed);
            let mut place = 0.0_f32;
            while place < 1900.0 {
                let mut output = [9.0; 5];
                voice.render_samples(&recording, &mut output).unwrap();
                for sample in output {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "the place is below 2,000"
                    )]
                    let whole = place as usize;
                    let expected = if place > last {
                        0.0
                    } else {
                        let next = samples.get(whole + 1).copied().unwrap_or_default();
                        samples[whole] + (next - samples[whole]) * place.fract()
                    };
                    assert!((sample - expected).abs() < 1e-6, "{count} at {place}");
                    place += speed;
                }
            }
        }
    }
}

#[test]
fn a_start_after_the_last_sample_gives_silence() {
    let data = random_blocks(4);
    let mut voice = decoder(1.0);
    for count in [0, 1, 2, 300, 301, 505, 506, 507] {
        let recording = first_samples(&data, count);
        for start in (count..2020).chain([u32::MAX]) {
            voice.start_at(start);
            voice.render_samples(&recording, &mut []).unwrap();
            for _ in 0..3 {
                let mut output = [9.0; 7];
                voice.render_samples(&recording, &mut output).unwrap();
                assert_eq!(output, [0.0; 7], "from {start} after {count}");
            }
        }
    }
}

#[test]
fn a_recording_is_played_as_soon_as_the_next_frame_lies_behind_its_last_sample() {
    let data = random_blocks(3);
    for count in [1011, 1012, 1013, 1300, 1514, 1515] {
        let samples = first_samples(&data, count);
        for start in [0, 504, 505, 1010, count - 1] {
            let mut decoder = decoder(1.0);
            decoder.start_at(start);
            let mut left = count - start;
            while left > 0 {
                assert!(!decoder.has_played(&samples), "{count} {start} {left}");
                let frames = left.min(7);
                let mut output = vec![0.0; usize::try_from(frames).unwrap()];
                decoder.render_samples(&samples, &mut output).unwrap();
                left -= frames;
            }
            assert!(decoder.has_played(&samples), "{count} {start}");
            decoder.render_samples(&samples, &mut [0.0; 3000]).unwrap();
            assert!(decoder.has_played(&samples), "{count} {start}");
        }
    }
}

#[test]
fn the_first_samples_play_like_a_shorter_recording() {
    let data = random_blocks(4);
    let samples = Samples::new(&data, 1700).unwrap();
    for count in [1, 2, 504, 505, 506, 1009, 1010, 1011, 1515, 1516, 1699] {
        let part = samples.first(count);
        let shorter = first_samples(&data, count);
        for speed in [0.7, 1.0, 3.9] {
            let play = |samples: &Samples<'_>| {
                let mut output = [9.0; 2600];
                decoder(speed).render_samples(samples, &mut output).unwrap();
                output
            };
            assert_eq!(play(&part), play(&shorter), "{count}");
        }
    }
    for count in [1700, 1701, 2020, 2021, u32::MAX] {
        let mut output = [[0; BLOCK_SAMPLES]; 2];
        assert_eq!(samples.first(count).decode_block(3, &mut output[0]), 185);
        samples.decode_block(3, &mut output[1]);
        assert_eq!(output[0], output[1]);
    }
    assert_eq!(samples.first(0).decode_block(0, &mut [0; BLOCK_SAMPLES]), 0);
}

#[test]
fn the_samples_left_fall_by_the_speed_in_each_frame() {
    let data = random_blocks(4);
    let samples = Samples::new(&data, 1700).unwrap();
    for (speed, start) in [(1.0, 0), (0.5, 504), (0.625, 505), (3.25, 1011)] {
        let mut decoder = decoder(speed);
        decoder.start_at(start);
        let mut expected = 1699.0 - f32::from(u16::try_from(start).unwrap());
        for _ in 0..700 {
            assert_eq!(decoder.samples_left(&samples), expected, "{speed}");
            assert_eq!(decoder.has_played(&samples), expected < 0.0);
            decoder.render_samples(&samples, &mut [0.0; 5]).unwrap();
            expected -= 5.0 * speed;
        }
    }
    let mut decoder = decoder(1.0);
    decoder.start_at(u32::MAX);
    assert!(decoder.samples_left(&samples) < -1e9);
}

#[test]
fn a_decoded_block_holds_the_samples_of_the_reference_decoder() {
    let data = random_blocks(89);
    let samples = Samples::new(&data, 89 * 505 - 3).unwrap();
    let expected = reference(&data);
    for (place, expected) in expected.chunks(505).enumerate() {
        let mut output = [0; BLOCK_SAMPLES];
        let count = samples.decode_block(u32::try_from(place).unwrap(), &mut output);
        assert_eq!(count, if place == 88 { 502 } else { 505 });
        let output: Vec<f32> = output.map(|sample| f32::from(sample) / 32_768.0).into();
        assert_eq!(output[..count], expected[..count]);
    }
    for block in [89, 90, u32::MAX] {
        assert_eq!(samples.decode_block(block, &mut [0; BLOCK_SAMPLES]), 0);
    }
}
