use core::hash::{Hash as _, Hasher as _};
use std::hash::DefaultHasher;

use vave_kernels::{CANONICAL_NAN, Kernel, Memory};

const ONE: u32 = 0x3f80_0000;
const INFINITY: u32 = 0x7f80_0000;

fn results(name: &str) -> Vec<u32> {
    let kernel = Kernel::ALL
        .into_iter()
        .find(|kernel| kernel.name() == name)
        .unwrap();
    results_in(&mut Memory::new(), kernel)
}

fn results_in(memory: &mut Memory, kernel: Kernel) -> Vec<u32> {
    let mut words = Vec::new();
    kernel.run(memory, &mut |word| words.push(word));
    words
}

/// Returns the number of words and their digest, as a kernel names those of its results.
fn summary(words: &[u32]) -> (usize, u64) {
    let digest = words
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    (words.len(), digest)
}

/// Returns a hash of everything that the memory holds.
fn content(memory: &Memory) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{memory:?}").hash(&mut hasher);
    hasher.finish()
}

fn energy(words: &[u32]) -> f64 {
    words
        .iter()
        .map(|word| f64::from(f32::from_bits(*word)).powi(2))
        .sum()
}

#[test]
fn every_kernel_emits_its_known_results() {
    let wrong: Vec<_> = Kernel::ALL
        .into_iter()
        .map(|kernel| (kernel, summary(&results_in(&mut Memory::new(), kernel))))
        .filter(|(kernel, found)| *found != kernel.known_results())
        .map(|(kernel, found)| (kernel.name(), found))
        .collect();
    assert!(wrong.is_empty(), "other results: {wrong:#x?}");
}

#[test]
fn a_kernel_finds_nothing_of_the_one_before_it() {
    let alone = Kernel::ALL.map(|kernel| {
        let mut memory = Memory::new();
        kernel.run(&mut memory, &mut |_| {});
        (kernel, content(&memory))
    });
    let forward = alone.iter();
    let backward = alone.iter().rev();
    let twice = alone.iter().flat_map(|entry| [entry, entry]);
    let mut memory = Memory::new();
    let mut before = content(&memory);
    for (kernel, content_alone) in forward.chain(backward).chain(twice) {
        let name = kernel.name();
        let found = summary(&results_in(&mut memory, *kernel));
        assert_eq!(found, kernel.known_results(), "{name}");
        let after = content(&memory);
        let uses_no_memory = matches!(name, "voice-plan" | "voice-plan-quiet" | "waveform");
        let is_untouched = uses_no_memory && after == before;
        assert!(
            after == *content_alone || is_untouched,
            "{name} leaves other memory"
        );
        before = after;
    }
}

#[test]
fn a_smaller_memory_that_other_kernels_have_used_changes_nothing() {
    let mut memory = Memory::new();
    let mut memory = memory.engine();
    let mut empty = Vec::new();
    for kernel in Kernel::ALL.into_iter().chain(Kernel::ALL.into_iter().rev()) {
        let mut words = Vec::new();
        kernel.trace_engine(&mut memory, &mut |event| words.push(event.word()));
        if words.is_empty() {
            empty.push(kernel.name());
        } else {
            assert_eq!(summary(&words), kernel.known_results(), "{}", kernel.name());
        }
    }
    assert!(empty.contains(&"sequencer"));
    assert!(
        !empty
            .iter()
            .any(|name| name.starts_with("load") || *name == "delay")
    );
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
