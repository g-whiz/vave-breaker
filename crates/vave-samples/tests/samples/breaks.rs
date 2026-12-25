use vave_dsp::three_bit::{BLOCK_SAMPLES, Samples};

const DATA: &[u8] = include_bytes!("../../../../assets/breaks/breaks.bin");
const BLOCK_BYTES: usize = 192;
const TABLE: &str = include_str!("../../../../assets/breaks/breaks.tsv");

/// Decodes every block of every break, and checks that its samples are those of a drum
/// recording at the level that `vave-samples` sets.
#[test]
fn the_breaks_of_the_firmware_match_their_table() {
    let mut rest = DATA;
    let mut bars = 0;
    let mut lines = TABLE.lines();
    assert_eq!(lines.next(), Some("bars\tsamples\trate\tname"));
    for line in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        let [bars_here, count, rate, name] = fields[..] else {
            panic!("{line:?} has other columns");
        };
        let samples: u32 = count.parse().unwrap();
        let rate: f64 = rate.parse().unwrap();
        let bars_here: u32 = bars_here.parse().unwrap();
        let blocks = usize::try_from(samples).unwrap().div_ceil(BLOCK_SAMPLES);
        let (data, after) = rest.split_at(blocks * BLOCK_BYTES);
        rest = after;
        bars += bars_here;

        let beats = f64::from(bars_here) * 4.0;
        let tempo = beats * 60.0 * rate / f64::from(samples);
        assert!((90.0..150.0).contains(&tempo), "{name}: {tempo} BPM");
        assert!((21_700.0..22_000.0).contains(&rate), "{name}: {rate} Hz");

        let recording = Samples::new(data, samples).unwrap();
        let mut block = [0; BLOCK_SAMPLES];
        let mut loudest = 0;
        for number in 0..u32::try_from(blocks).unwrap() {
            let decoded = recording.decode_block(number, &mut block);
            assert_eq!(decoded, BLOCK_SAMPLES, "{name}, block {number}");
            loudest = block
                .iter()
                .fold(loudest, |most, sample| sample.unsigned_abs().max(most));
        }
        assert!(
            (26_000..=32_768).contains(&loudest),
            "{name}: loudest sample {loudest}"
        );
    }
    assert!(rest.is_empty(), "{} bytes are left over", rest.len());
    assert_eq!(bars, 11);
}
