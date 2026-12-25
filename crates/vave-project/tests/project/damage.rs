use vave_project::{LoadError, LoadFault, StoredCopy};

use crate::{
    compare::assert_same,
    files,
    random::Random,
    raw::{BODY, Bytes, SMALL, body_of, correct, load, load_over, stored},
};

/// Loads damaged bytes, which gives an error and leaves the open project alone,
/// or gives a project that survives a round trip.
fn check(bytes: &Bytes) {
    if StoredCopy::read(bytes).is_none() {
        return;
    }
    if let Ok(project) = load_over(&SMALL, bytes) {
        assert_same(&project, &load(&stored(&project)).unwrap());
    }
}

fn check_with_and_without_checksum(mut bytes: Bytes) {
    check(&bytes);
    let length = u32::from_le_bytes(*bytes[12..].first_chunk().unwrap());
    if usize::try_from(length).unwrap() <= bytes.len() - BODY {
        correct(&mut bytes);
        check(&bytes);
    }
}

/// Returns the number of bytes up to the end of the body.
fn used(bytes: &Bytes) -> usize {
    BODY + body_of(bytes).len()
}

/// Shortens the body, and erases what followed.
fn truncate(bytes: &Bytes, length: usize) -> Bytes {
    let mut bytes = bytes.clone();
    bytes[BODY + length..].fill(0xff);
    check(&bytes);
    let length = u32::try_from(length).unwrap();
    bytes[12..16].copy_from_slice(&length.to_le_bytes());
    correct(&mut bytes);
    bytes
}

fn change_bits(places: impl Fn(usize) -> Vec<usize>) {
    for (_, file, _) in files::all() {
        for place in places(used(&file)) {
            for bit in 0..8 {
                let mut bytes = file.clone();
                bytes[place] ^= 1 << bit;
                check_with_and_without_checksum(bytes);
            }
        }
    }
}

fn change_randomly(seed: u32, count: u32) {
    let random = &mut Random::new(seed);
    for (_, file, _) in files::all() {
        for _ in 0..count {
            let mut bytes = file.clone();
            for _ in 0..=random.below(5) {
                let place = random.place(used(&file));
                bytes[place] = if random.chance(50) {
                    random.byte()
                } else {
                    random.item(&[0, 1, 0x10, 0x20, 0x7f, 0x80, 0xff])
                };
            }
            check_with_and_without_checksum(bytes);
        }
    }
}

/// Returns the lengths of the bodies that end with each section, from the shortest on.
fn section_ends(body: &[u8]) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut end = 0;
    while let Some([_, _, low, high]) = body.get(end..end + 4) {
        end += 4 + usize::from(u16::from_le_bytes([*low, *high]));
        ends.push(end);
    }
    assert_eq!(end, body.len());
    ends
}

/// Checks that a body with only some of its bytes loads if whole sections are left, and is
/// refused otherwise.
fn check_truncation(name: &str, file: &Bytes, length: usize) {
    let fault = load_over(&SMALL, &truncate(file, length)).map_err(LoadError::fault);
    let expected = match length {
        0 => Err(LoadFault::MissingSection),
        _ if section_ends(body_of(file)).contains(&length) => Ok(()),
        _ => Err(LoadFault::Truncated),
    };
    assert_eq!(fault.map(|_| ()), expected, "{name} {length}");
}

#[test]
fn some_truncated_projects_are_refused() {
    for (name, file, _) in files::all() {
        let length = body_of(&file).len();
        let ends = section_ends(body_of(&file)).into_iter();
        let near_ends = ends.flat_map(|end| [end - 1, end, end + 1, end + 4]);
        for length in (0..length).step_by(97).chain(near_ends) {
            if length <= body_of(&file).len() {
                check_truncation(name, &file, length);
            }
        }
    }
}

#[test]
fn some_changed_bits_cause_no_panic() {
    change_bits(|used| {
        (0..40)
            .step_by(3)
            .chain((512..used).step_by(1_009))
            .collect()
    });
}

#[test]
fn some_random_changes_cause_no_panic() {
    change_randomly(1, 300);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn every_truncated_project_is_refused() {
    for (name, file, _) in files::all() {
        for length in 0..=body_of(&file).len() {
            check_truncation(name, &file, length);
        }
    }
}

/// The number of tests that share the bytes of the files.
const PARTS: usize = 8;

macro_rules! every_bit {
    ($($name:ident: $part:literal;)*) => {
        const _: () = assert!([$($part),*].len() == PARTS, "a part is missing");
        $(
            #[test]
            #[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
            fn $name() {
                change_bits(|used| ($part..used).step_by(PARTS).collect());
            }
        )*
    };
}

every_bit! {
    no_changed_bit_causes_a_panic_in_part_1: 0;
    no_changed_bit_causes_a_panic_in_part_2: 1;
    no_changed_bit_causes_a_panic_in_part_3: 2;
    no_changed_bit_causes_a_panic_in_part_4: 3;
    no_changed_bit_causes_a_panic_in_part_5: 4;
    no_changed_bit_causes_a_panic_in_part_6: 5;
    no_changed_bit_causes_a_panic_in_part_7: 6;
    no_changed_bit_causes_a_panic_in_part_8: 7;
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn many_random_changes_cause_no_panic() {
    change_randomly(2, 100_000);
}
