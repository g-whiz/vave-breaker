use audio_codec_algorithms::decode_adpcm_ima_ms;
use vave_dsp::decoder::{DecodeError, Decoder, Samples, Speed};

use crate::support::{
    SAMPLE_RATE, decibels, random::Random, range::assert_range,
    splits::assert_splits_change_nothing, stability::assert_stays_finite,
};

const STEP_SIZES: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10_442, 11_487, 12_635, 13_899, 15_289, 16_818, 18_500, 20_350, 22_385, 24_623, 27_086, 29_794,
    32_767,
];

/// Encodes `samples`, whose number is a multiple of 505, into blocks of 256
/// bytes.
fn encode(samples: &[i16]) -> Vec<u8> {
    let (blocks, rest) = samples.as_chunks::<505>();
    assert_eq!(rest, []);
    let mut data = Vec::new();
    let mut index = 0_usize;
    for [first, others @ ..] in blocks {
        data.extend(first.to_le_bytes());
        data.extend([u8::try_from(index).unwrap(), 0]);
        let mut predicted = i32::from(*first);
        let codes = others.iter().map(|sample| {
            let step = STEP_SIZES[index];
            let wanted = i32::from(*sample) - predicted;
            let size = (wanted.abs() * 4 / step).min(7);
            let quantized = [4, 2, 1]
                .into_iter()
                .zip([step, step >> 1, step >> 2])
                .filter(|(bit, _)| size & bit != 0)
                .fold(step >> 3, |sum, (_, part)| sum + part);
            predicted = (predicted + quantized * if wanted < 0 { -1 } else { 1 })
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX));
            index = if size < 4 {
                index.saturating_sub(1)
            } else {
                (index + 2 * usize::try_from(size - 3).unwrap()).min(88)
            };
            u8::try_from(size).unwrap() | if wanted < 0 { 8 } else { 0 }
        });
        let codes: Vec<u8> = codes.collect();
        data.extend(codes.as_chunks::<2>().0.iter().map(|[a, b]| a | b << 4));
    }
    data
}

/// Returns blocks of random codes, whose headers together hold every step index.
fn random_blocks(blocks: usize) -> Vec<u8> {
    let mut random = Random::new(21);
    let mut data = vec![0; blocks * 256];
    data.fill_with(|| random.word().to_le_bytes()[3]);
    for (place, block) in data.as_chunks_mut::<256>().0.iter_mut().enumerate() {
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

fn scaled(samples: &[i16]) -> Vec<f32> {
    let scaled = samples.iter().map(|sample| f32::from(*sample) / 32_768.0);
    scaled.collect()
}

#[test]
fn a_speed_keeps_its_range() {
    assert_range(Speed::new, Speed::value, 0.015_625, 4.0);
}

/// Decodes blocks of 256 bytes with a decoder that this project did not write.
fn reference(data: &[u8]) -> Vec<i16> {
    let mut samples = vec![0; data.len() / 256 * 505];
    for (block, decoded) in data
        .as_chunks::<256>()
        .0
        .iter()
        .zip(samples.as_chunks_mut::<505>().0)
    {
        decode_adpcm_ima_ms(block, false, decoded).unwrap();
    }
    samples
}

#[test]
fn the_reference_decoder_reads_the_block_format() {
    let mut data = [0; 512];
    data[..5].copy_from_slice(&[0xe8, 0x03, 0, 0, 0xf7]);
    data[256..260].copy_from_slice(&[0x18, 0xfc, 16, 0]);
    let samples = reference(&data);
    assert_eq!(samples.len(), 1010);
    assert_eq!(samples[..5], [1000, 1011, 981, 985, 988]);
    assert_eq!(samples[505..508], [-1000, -996, -993]);
}

#[test]
fn a_decoding_error_says_what_is_wrong() {
    let text = [
        DecodeError::Truncated,
        DecodeError::StepIndex,
        DecodeError::Count,
    ]
    .map(|error| error.to_string());
    let expected = [
        "data ends inside a block",
        "step index above 88",
        "wrong number of samples",
    ];
    assert_eq!(text, expected);
}

#[test]
fn the_state_is_small() {
    assert!(size_of::<Decoder>() <= 32, "{}", size_of::<Decoder>());
}

#[test]
fn a_decoder_agrees_with_the_reference_decoder() {
    let data = random_blocks(200);
    let expected = scaled(&reference(&data));
    assert_eq!(render(&mut decoder(1.0), &data, expected.len()), expected);
}

#[test]
fn an_encoded_sine_keeps_its_quality() {
    let turn = core::f64::consts::TAU * 1000.0 / SAMPLE_RATE;
    #[expect(clippy::cast_possible_truncation, reason = "the amplitude is 16,422")]
    let sine: Vec<i16> = (0..505 * 100)
        .map(|frame| (32_768.0 * 10_f64.powf(-0.3) * (turn * f64::from(frame)).sin()) as i16)
        .collect();
    let decoded = render(&mut decoder(1.0), &encode(&sine), sine.len());
    let power = |samples: &mut dyn Iterator<Item = f64>| samples.map(|x| x * x).sum::<f64>();
    let sine: Vec<f64> = sine.into_iter().map(|x| f64::from(x) / 32_768.0).collect();
    let noise = power(&mut decoded.iter().zip(&sine).map(|(a, b)| f64::from(*a) - b));
    let ratio = decibels((power(&mut sine.iter().copied()) / noise).sqrt());
    assert!(ratio >= 20.0, "the ratio is {ratio} dB");
}

#[test]
fn a_start_at_any_sample_continues_like_the_whole_recording() {
    let data = random_blocks(3);
    let expected = scaled(&reference(&data));
    let mut decoder = decoder(1.0);
    for start in 0..expected.len() {
        decoder.start_at(u32::try_from(start).unwrap());
        let frames = (expected.len() - start).min(20);
        let output = render(&mut decoder, &data, frames);
        assert_eq!(output, expected[start..start + frames], "from {start}");

        decoder.start_at(u32::try_from(start % 505).unwrap());
        let output = render(&mut decoder, &data[start / 505 * 256..], frames);
        assert_eq!(output, expected[start..start + frames], "block of {start}");
    }
}

#[test]
fn other_speeds_interpolate_in_a_straight_line() {
    let data = random_blocks(9);
    let mut samples = scaled(&reference(&data));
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
    let expected = scaled(&reference(&data));
    let mut decoder = decoder(2.0);
    render(&mut decoder, &data, 100);
    decoder.set(Speed::new(1.0).unwrap());
    assert_eq!(render(&mut decoder, &data, 400), expected[200..600]);
}

#[test]
fn the_end_of_the_data_is_followed_by_silence() {
    let data = random_blocks(1);
    let expected = scaled(&reference(&data));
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
fn two_decoders_fade_from_one_slice_to_another() {
    let data = random_blocks(4);
    let samples = scaled(&reference(&data));
    let (mut old, mut new) = (decoder(1.0), decoder(1.0));
    old.start_at(300);
    new.start_at(1300);
    let (mut from, mut to) = ([0.0; 32], [0.0; 32]);
    for tick in 0..4 {
        old.render(&data, &mut from).unwrap();
        new.render(&data, &mut to).unwrap();
        assert_eq!(from, samples[300 + tick * 32..][..32]);
        assert_eq!(to, samples[1300 + tick * 32..][..32]);
    }
}

#[test]
fn truncated_data_is_refused() {
    let data = random_blocks(2);
    for length in (1..512).filter(|length| length % 256 != 0) {
        let mut voice = decoder(1.0);
        let mut output = [9.0; 128];
        let result = voice.render(&data[..length], &mut output);
        assert_eq!(result, Err(DecodeError::Truncated), "{length} bytes");
        assert_eq!(output, [0.0; 128]);
    }
}

#[test]
fn a_step_index_above_88_is_refused_when_playback_reaches_it() {
    let mut data = random_blocks(3);
    let expected = scaled(&reference(&data));
    for index in 89..=u8::MAX {
        data[258] = index;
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
fn corrupt_data_gives_an_error_or_a_sound_within_full_scale() {
    let mut random = Random::new(33);
    let mut voice = decoder(1.0);
    let (mut errors, mut sounds) = (0, 0);
    for _ in 0..20_000 {
        let length = usize::try_from(random.word() >> 21).unwrap();
        let length = if random.word() >> 30 == 0 {
            length
        } else {
            length / 256 * 256
        };
        let mut data = vec![0; length];
        data.fill_with(|| random.word().to_le_bytes()[3]);
        if random.word() >> 31 == 0 {
            voice.start_at(random.word() >> 19);
        }
        voice.set(Speed::new(random.between(0.015_625, 4.0)).unwrap());
        let mut output = [9.0; 128];
        match voice.render(&data, &mut output) {
            Ok(()) => sounds += 1,
            Err(_) => errors += 1,
        }
        assert!(output.iter().all(|sample| (-1.0..=1.0).contains(sample)));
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
            let result = Samples::new(&data[..256 * blocks], count);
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
    for length in [1, 255, 257, data.len() - 1] {
        let error = Samples::new(&data[..length], 505).err();
        assert_eq!(error, Some(DecodeError::Truncated));
    }
    for block in [0, 44, 88] {
        for index in [89, 255] {
            let mut damaged = data.clone();
            damaged[256 * block + 2] = index;
            let error = Samples::new(&damaged, 89 * 505).err();
            assert_eq!(error, Some(DecodeError::StepIndex));
        }
    }
}

/// Returns the first `count` samples of `data`, which can hold further blocks.
fn first_samples(data: &[u8], count: u32) -> Samples<'_> {
    let blocks = usize::try_from(count.div_ceil(505)).unwrap();
    Samples::new(&data[..256 * blocks], count).unwrap()
}

#[test]
fn the_last_sample_is_followed_by_silence_wherever_it_is() {
    let data = random_blocks(3);
    let samples = scaled(&reference(&data));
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
    let samples = scaled(&reference(&data));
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
fn a_frame_directly_after_the_last_sample_is_silent() {
    let data = random_blocks(1);
    let mut voice = decoder(11_184_811.0 / 16_777_216.0);
    let mut output = [9.0; 4];
    let recording = first_samples(&data, 3);
    voice.render_samples(&recording, &mut output).unwrap();
    assert!(output[2].abs() > 0.0);
    assert_eq!(output[3], 0.0);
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
