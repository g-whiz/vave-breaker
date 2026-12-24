use vave_dsp::SAMPLE_RATE;
use vave_engine::{
    Recording, SampleFormat,
    chops::{Chop, ChopError, ChopLength, Chops},
};

fn recording(data: &[u8], samples: u32, bars: u8) -> Recording<'_> {
    Recording::new(SampleFormat::ThreeBit, data, SAMPLE_RATE, samples, bars).unwrap()
}

#[test]
fn a_chop_outside_the_limits_is_refused() {
    let largest = Chop::MAX_END;
    for (recording, start, end, expected) in [
        (0, 0, 256, None),
        (63, largest - 256, largest, None),
        (64, 0, 256, Some(ChopError::Recording)),
        (0, 0, 255, Some(ChopError::Length)),
        (0, 0, 0, Some(ChopError::Length)),
        (0, 500, 500, Some(ChopError::Length)),
        (0, 501, 500, Some(ChopError::Length)),
        (0, u32::MAX, 500, Some(ChopError::Length)),
        (0, 0, largest + 1, Some(ChopError::End)),
        (0, 0, u32::MAX, Some(ChopError::End)),
    ] {
        let chop = Chop::new(recording, start, end);
        assert_eq!(chop.err(), expected, "{start} {end}");
        if let Ok(chop) = chop {
            assert_eq!((chop.start(), chop.end()), (start, end));
            assert_eq!(chop.recording(), recording);
        }
    }
}

#[test]
fn a_changed_chop_changes_no_other() {
    let mut chops = Chops::new();
    let chop = |start| Chop::new(1, start, start + 300).unwrap();
    for number in 0..16 {
        assert_eq!(chops.get(number), None);
        chops.set(number, Some(chop(u32::from(number)))).unwrap();
    }
    chops.set(7, Some(chop(99))).unwrap();
    chops.set(15, None).unwrap();
    for number in 0..15 {
        let start = if number == 7 { 99 } else { u32::from(number) };
        assert_eq!(chops.get(number), Some(chop(start)));
    }
    let before = chops.clone();
    for number in 15..=u8::MAX {
        assert_eq!(chops.get(number), None);
        if number > 15 {
            assert_eq!(chops.set(number, None), Err(ChopError::Number));
        }
    }
    assert_eq!(chops, before);
}

#[test]
fn equal_parts_join_and_leave_the_other_chops_empty() {
    let data = vec![0; 192 * 200];
    let samples = 505 * 200 - 7;
    for bars in 1..=4 {
        for (length, per_bar) in [
            (ChopLength::Sixteenth, 16),
            (ChopLength::Eighth, 8),
            (ChopLength::Quarter, 4),
        ] {
            let mut chops = Chops::new();
            let stale = Chop::new(1, 0, 1000).unwrap();
            chops.set(15, Some(stale)).unwrap();
            let source = recording(&data, samples, bars);
            chops.divide(9, &source, length).unwrap();
            let count = per_bar * u32::from(bars);
            for number in 0..16 {
                let place = |part: u32| samples * part / count;
                let part = u32::from(number);
                let expected =
                    (part < count).then(|| Chop::new(9, place(part), place(part + 1)).unwrap());
                assert_eq!(chops.get(number), expected, "{length:?} {bars} {number}");
            }
        }
    }
}

#[test]
fn the_parts_of_the_longest_recording_are_exact() {
    let samples = Chop::MAX_END;
    let data = vec![0; usize::try_from(samples.div_ceil(505)).unwrap() * 192];
    let mut chops = Chops::new();
    chops
        .divide(0, &recording(&data, samples, 4), ChopLength::Quarter)
        .unwrap();
    for number in 0..16 {
        let place = |part: u64| u32::try_from(u64::from(samples) * part / 16).unwrap();
        let expected = Chop::new(0, place(number), place(number + 1)).unwrap();
        assert_eq!(chops.get(u8::try_from(number).unwrap()), Some(expected));
    }
}

#[test]
fn a_recording_that_cannot_be_divided_changes_nothing() {
    let data = vec![0; 192 * 100];
    let mut chops = Chops::new();
    let mut divide = |recording: u8, source: &Recording<'_>| {
        let before = chops.clone();
        let result = chops.divide(recording, source, ChopLength::Sixteenth);
        assert_eq!(result.is_err(), chops == before);
        result
    };
    assert_eq!(divide(0, &recording(&data[..192 * 9], 4096, 1)), Ok(()));
    assert_eq!(
        divide(0, &recording(&data[..192 * 9], 4095, 1)),
        Err(ChopError::Length)
    );
    assert_eq!(
        divide(64, &recording(&data, 50_000, 1)),
        Err(ChopError::Recording)
    );
    let four_bit = Recording::new(SampleFormat::FourBit, &[0; 256], SAMPLE_RATE, 505, 1);
    assert_eq!(divide(0, &four_bit.unwrap()), Err(ChopError::Format));
    let data = vec![0; 192 * 33_300];
    let source = recording(&data, 505 * 33_300, 1);
    assert_eq!(divide(0, &source), Err(ChopError::End));
}
