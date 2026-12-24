use vave_kernels::{CANONICAL_NAN, Kernel, Memory};

use crate::dsp;

const ONE: u32 = 0x3f80_0000;
const INFINITY: u32 = 0x7f80_0000;

fn results(name: &str) -> Vec<u32> {
    results_in(&mut Memory::new(), name)
}

fn results_in(memory: &mut Memory, name: &str) -> Vec<u32> {
    let kernel = Kernel::ALL
        .into_iter()
        .find(|kernel| kernel.name() == name)
        .unwrap();
    let mut words = Vec::new();
    kernel.run(memory, &mut |word| words.push(word));
    words
}

fn digest(words: &[u32]) -> u64 {
    words
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

fn energy(words: &[u32]) -> f64 {
    words
        .iter()
        .map(|word| f64::from(f32::from_bits(*word)).powi(2))
        .sum()
}

#[test]
fn every_kernel_emits_its_known_results() {
    let known = Kernel::ALL.map(|kernel| {
        let words = results(kernel.name());
        (kernel.name(), words.len(), digest(&words))
    });
    let mut expected = dsp::KNOWN.concat();
    expected.extend([
        ("empty", 2560, 0xd840_1ec8_80f7_01ba),
        ("ramp", 1502, 0x4167_e127_c1b0_e748),
        ("biquad", 3000, 0x3a92_fd4d_0204_8980),
        ("sine", 1000, 0xa19b_a0a6_80ec_aafc),
        ("exp2", 1005, 0x5229_f4da_0149_3070),
        ("tan", 1005, 0x18f0_1c44_7574_0434),
        ("log2", 1005, 0x838c_3938_1dfa_9786),
        ("modulation", 435, 0x540c_5222_d844_f3c6),
        ("sequencer", 1279, 0xae18_ec96_311b_3193),
        ("project", 107, 0x9c2e_196d_32aa_fdb7),
        ("saturating", 12000, 0x935e_1fa1_7a69_70a6),
        ("wide", 14000, 0x05ca_3db1_5608_cc3d),
        ("float", 16000, 0x35a0_280c_c713_6b5f),
        ("subnormal", 2000, 0x272c_df08_b162_3c52),
        ("nan", 8, 0x013c_e38d_baa1_26b5),
    ]);
    assert_eq!(known[..], expected, "the results are {known:#x?}");
}

#[test]
fn memory_that_other_kernels_have_used_changes_nothing() {
    let mut memory = Memory::new();
    for _ in 0..2 {
        for kernel in Kernel::ALL {
            let name = kernel.name();
            assert_eq!(results_in(&mut memory, name), results(name), "{name}");
        }
    }
}

#[test]
fn a_stored_project_loads_and_gives_the_same_copy() {
    let words = results("project");
    let [
        _refused,
        first_written,
        first,
        loaded,
        written,
        second,
        ref damaged @ ..,
        last,
    ] = words[..]
    else {
        panic!("too few results");
    };
    assert_eq!([first_written, loaded, written, last], [1, 0, 1, 0]);
    assert_eq!(first, second);
    let (_, corrected) = damaged.split_at(20);
    let is_in_a_section = |result: &&u32| (1 << 16..u32::MAX).contains(*result);
    let refused = corrected.iter().filter(is_in_a_section).count();
    assert!(
        refused > 10,
        "the checks of the records refuse {refused} copies"
    );
}

#[test]
fn integer_edge_cases_saturate() {
    let words = results("saturating");
    let rounds: Vec<&[u32]> = words.chunks(12).collect();
    let (one_and_zero, max_and_one, min_and_one, all_and_one, min_and_all) =
        (rounds[1], rounds[13], rounds[14], rounds[15], rounds[62]);
    assert_eq!(max_and_one[0], i32::MAX.cast_unsigned());
    assert_eq!(min_and_one[1], i32::MIN.cast_unsigned());
    assert_eq!(min_and_all[2], i32::MAX.cast_unsigned());
    assert_eq!(all_and_one[3], u32::MAX);
    assert_eq!(one_and_zero[9..11], [7, 9], "a division by zero");
    assert_eq!(min_and_all[9], 7, "a quotient that overflows");
}

#[test]
fn float_edge_cases_convert_and_canonicalize() {
    let words = results("float");
    let rounds: Vec<&[u32]> = words.chunks(16).collect();
    let (infinity_and_zero, nan_and_zero) = (rounds[6], rounds[7]);
    assert_eq!(infinity_and_zero[0], INFINITY);
    assert_eq!(infinity_and_zero[2], CANONICAL_NAN, "infinity times zero");
    assert_eq!(infinity_and_zero[6], i32::MAX.cast_unsigned());
    assert_eq!(infinity_and_zero[7], u32::MAX);
    assert_eq!(infinity_and_zero[15], ONE, "infinity clamped to one");
    assert_eq!(nan_and_zero[..5], [CANONICAL_NAN; 5]);
    assert_eq!(nan_and_zero[5..8], [0; 3], "a NaN compared and converted");
}

#[test]
fn a_nan_is_canonical_when_computed_and_ignored_by_min_and_max() {
    assert_eq!(
        results("nan"),
        [
            CANONICAL_NAN,
            CANONICAL_NAN,
            CANONICAL_NAN,
            CANONICAL_NAN,
            ONE,
            ONE,
            0,
            0,
        ]
    );
}

#[test]
fn the_filters_pass_what_lies_below_their_frequency_and_then_decay() {
    let words = results("biquad");
    let [middle, low, high] = [0, 1000, 2000].map(|start| {
        let (driven, undriven) = words[start..start + 1000].split_at(500);
        assert!(
            energy(&undriven[400..]) < energy(driven),
            "the filter at {start} does not decay"
        );
        energy(driven)
    });
    assert!(0.0 < low && low < middle && middle < high);
}

#[test]
fn the_decay_passes_through_subnormal_numbers() {
    assert!(
        results("subnormal")
            .into_iter()
            .any(|word| f32::from_bits(word).is_subnormal())
    );
}
