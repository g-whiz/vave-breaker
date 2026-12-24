use vave_project::{BODY_BYTES, PLACE_BYTES, Project, StoredCopy};

use crate::raw::{Bytes, Image, crc};

fn empty() -> Image {
    Image::of(&Project::new())
}

/// Writes the checksum of the header again after a change.
fn correct_header(bytes: &mut Bytes) {
    let header = crc(&bytes[..36]).to_le_bytes();
    bytes[36..40].copy_from_slice(&header);
}

#[test]
fn a_header_with_a_wrong_number_is_no_copy() {
    assert!(StoredCopy::read(&empty().bytes()).is_some());
    let mut images = [empty(), empty(), empty(), empty()];
    images[0].sequence = 0;
    images[1].version = 0;
    images[2].magic = *b"VBPC";
    images[3].slot = 4;
    for image in images {
        assert!(StoredCopy::read(&image.bytes()).is_none(), "{image:?}");
    }
    assert!(StoredCopy::read(&Box::new([0; PLACE_BYTES])).is_none());
    assert!(StoredCopy::read(&Box::new([0xff; PLACE_BYTES])).is_none());
}

#[test]
fn a_body_may_fill_the_flash_place_and_no_more() {
    assert_eq!(BODY_BYTES, 15_872);
    let mut bytes = Image::new(vec![7; BODY_BYTES]).bytes();
    let copy = StoredCopy::read(&bytes).unwrap();
    assert!(copy.is_intact() && copy.is_confirmed());
    for length in [15_873_u32, 0x0001_0000, u32::MAX] {
        bytes[12..16].copy_from_slice(&length.to_le_bytes());
        correct_header(&mut bytes);
        assert!(StoredCopy::read(&bytes).is_none(), "{length}");
    }
}

#[test]
fn every_bit_of_the_confirmation_counts() {
    let bytes = empty().bytes();
    assert!(StoredCopy::read(&bytes).unwrap().is_confirmed());
    for (place, bit) in (256..268).flat_map(|place| (0..8).map(move |bit| (place, bit))) {
        let mut bytes = bytes.clone();
        bytes[place] ^= 1 << bit;
        let copy = StoredCopy::read(&bytes).unwrap();
        assert!(!copy.is_confirmed(), "byte {place}, bit {bit}");
        assert!(copy.is_intact());
    }
}

#[test]
fn a_confirmation_belongs_to_one_header() {
    let mut other = empty();
    other.sequence = 2;
    let mut bytes = empty().bytes();
    bytes[256..512].copy_from_slice(&other.bytes()[256..512]);
    assert!(!StoredCopy::read(&bytes).unwrap().is_confirmed());
}
