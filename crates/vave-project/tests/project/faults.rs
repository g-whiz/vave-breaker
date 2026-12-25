use vave_mod::{Descriptor, ModuleDescriptor, ModuleKind, Patch};
use vave_project::{Catalogue, LoadError, LoadFault, ModuleLists, Project, StoredCopy};

use crate::{
    projects::typical,
    raw::{BODY, Image, Section, body, load},
};

/// 120 BPM, a share of 50, C chromatic, and quantization to a bar.
pub(crate) const SETTINGS: [u8; 10] = [0xe0, 0x2e, 0, 0, 3, 0, 0, 0, 0, 0];

/// The settings, and then one more section.
fn with(code: u8, content: &[u8]) -> Vec<Section> {
    vec![(1, SETTINGS.to_vec()), (code, content.to_vec())]
}

fn error(sections: &[Section]) -> LoadError {
    load(&Image::new(body(sections)).bytes()).unwrap_err()
}

/// Checks the fault of a section after the settings and its offset in the
/// content.
fn assert_fault(code: u8, content: &[u8], fault: LoadFault, offset: usize) {
    let error = error(&with(code, content));
    let place = (code, u16::try_from(18 + offset).unwrap());
    assert_eq!((error.fault(), error.position()), (fault, Some(place)));
}

/// Changes one byte of the settings.
fn settings_fault(offset: usize, byte: u8) -> LoadFault {
    let mut settings = SETTINGS;
    settings[offset] = byte;
    let error = error(&[(1, settings.to_vec())]);
    let (section, place) = error.position().unwrap();
    assert_eq!(section, 1);
    assert!((4..14).contains(&place));
    error.fault()
}

fn note(step: u8, pitch: u8) -> [u8; 12] {
    crate::projects::note(step, pitch).to_bytes()
}

/// A clip in the first place with 16 steps of a sixteenth note.
fn clip(notes: &[[u8; 12]], lanes: &[Vec<u8>]) -> Vec<u8> {
    let counts = [notes.len(), lanes.len()].map(|count| u8::try_from(count).unwrap());
    let mut clip = vec![0, 16, 3, counts[0], counts[1]];
    clip.extend(notes.as_flattened());
    clip.extend(lanes.concat());
    clip
}

/// A lane without values.
fn lane(lane: u8, place: u8, number: u8) -> Vec<u8> {
    let mut bytes = vec![lane, place, number, 0, 0, 0, 0];
    bytes.extend([0; 8]);
    bytes
}

/// The filter in the first insert, and `last` as the section after it.
fn after_filter(code: u8, last: &[u8]) -> LoadFault {
    let mut sections = with(0x11, &[1, 3, 0]);
    sections.push((code, last.to_vec()));
    error(&sections).fault()
}

#[test]
fn an_empty_body_misses_its_settings_at_no_place() {
    let error = error(&[]);
    assert_eq!(error.fault(), LoadFault::MissingSection);
    assert_eq!(error.position(), None);
    assert_eq!(error.to_string(), "missing settings");
}

#[test]
fn a_header_of_a_section_that_is_cut_off_lies_in_no_section() {
    let settings = body(&[(1, SETTINGS.to_vec())]);
    for length in 1..4 {
        for complete in [&[][..], &settings] {
            let cut_off = [complete, &[2, 0, 0][..length]].concat();
            let error = load(&Image::new(cut_off).bytes()).unwrap_err();
            assert_eq!(error.fault(), LoadFault::Truncated);
            assert_eq!(error.position(), None);
        }
    }
}

#[test]
fn settings_alone_are_a_project() {
    let sections = [(1, SETTINGS.to_vec())];
    let bytes = Image::new(body(&sections)).bytes();
    assert_eq!(bytes, crate::raw::stored(&Project::new()));
}

#[test]
fn a_body_with_another_checksum_is_damaged() {
    let mut bytes = Image::of(&typical()).bytes();
    bytes[BODY + 100] ^= 1;
    let error = load(&bytes).unwrap_err();
    assert_eq!(
        (error.fault(), error.position()),
        (LoadFault::Damaged, None)
    );
}

#[test]
fn a_newer_version_is_named_before_any_other_fault() {
    let mut image = Image::of(&typical());
    image.version = 2;
    image.reserved = [1; 5];
    image.name = [0xff; 12];
    let mut bytes = image.bytes();
    bytes[BODY] ^= 1;
    let error = load(&bytes).unwrap_err();
    assert_eq!(
        (error.fault(), error.position()),
        (LoadFault::NewerVersion, None)
    );
}

#[test]
fn every_reserved_byte_has_to_be_0() {
    for place in 0..5 {
        let mut image = Image::of(&Project::new());
        image.reserved[place] = 1;
        assert_eq!(load(&image.bytes()).unwrap_err().fault(), LoadFault::Header);
    }
    let mut content = body(&[(1, SETTINGS.to_vec())]);
    content[1] = 1;
    let error = load(&Image::new(content).bytes()).unwrap_err();
    assert_eq!(
        (error.fault(), error.position()),
        (LoadFault::Header, Some((1, 0)))
    );
}

#[test]
fn sections_and_records_that_end_early_are_truncated() {
    let whole = body(&with(3, &[0; 25]));
    for length in 1..whole.len() {
        let result = load(&Image::new(whole[..length].to_vec()).bytes());
        if length == 14 {
            assert!(result.is_ok());
        } else {
            assert_eq!(
                result.unwrap_err().fault(),
                LoadFault::Truncated,
                "{length}"
            );
        }
    }
    assert_fault(3, &[0; 24], LoadFault::Truncated, 23);
    assert_fault(
        0x14,
        &clip(&[note(0, 60)], &[])[..16],
        LoadFault::Truncated,
        5,
    );
}

#[test]
fn content_after_the_settings_is_refused() {
    let mut settings = SETTINGS.to_vec();
    settings.push(0);
    let error = error(&[(1, settings)]);
    let expected = (LoadFault::TrailingBytes, Some((1, 14)));
    assert_eq!((error.fault(), error.position()), expected);
}

#[test]
fn sections_that_no_version_1_has_are_refused() {
    for code in [0, 5, 0x0f, 0x10, 0x16, 0x46, 0x51, 0xf4, 0xff] {
        let error = error(&with(code, &[]));
        let expected = (LoadFault::UnknownSection, Some((code, 14)));
        assert_eq!((error.fault(), error.position()), expected);
    }
}

#[test]
fn a_project_without_settings_is_refused() {
    for sections in [vec![], vec![(3, vec![0; 25])]] {
        assert_eq!(error(&sections).fault(), LoadFault::MissingSection);
    }
}

#[test]
fn numbers_have_to_ascend() {
    let settings = (1, SETTINGS.to_vec());
    let twice = [settings.clone(), settings.clone()];
    assert_eq!(error(&twice).fault(), LoadFault::Order);
    let swapped = [settings, (0x13, vec![]), (0x11, vec![])];
    assert_eq!(error(&swapped).fault(), LoadFault::Order);

    assert_fault(3, &[0; 50], LoadFault::Order, 25);
    assert_fault(4, &[0; 14], LoadFault::Order, 7);
    assert_fault(2, &[1, 4, 0, 0, 4, 0], LoadFault::Order, 3);
    assert_fault(0x11, &[1, 4, 0, 1, 4, 0], LoadFault::Order, 3);
    assert_fault(0x12, &[2, 0, 0, 0, 1, 0, 0, 0], LoadFault::Order, 4);
    assert_fault(
        0x14,
        &[clip(&[], &[]), clip(&[], &[])].concat(),
        LoadFault::Order,
        5,
    );
    for notes in [
        [note(1, 60), note(0, 60)],
        [note(0, 61), note(0, 60)],
        [note(0, 60), note(0, 60)],
    ] {
        assert_fault(0x14, &clip(&notes, &[]), LoadFault::Order, 17);
    }
    let lanes = clip(&[], &[lane(1, 1, 0), lane(1, 1, 1)]);
    assert_eq!(after_filter(0x14, &lanes), LoadFault::Order);
    let connection = [0, 1, 0, 1, 0, 0, 0];
    assert_eq!(after_filter(0x13, &connection.repeat(2)), LoadFault::Order);
}

#[test]
fn settings_outside_their_ranges_are_refused() {
    for (offset, byte) in [(1, 0), (1, 0xff), (2, 12), (3, 18), (4, 6), (9, 2)] {
        assert_eq!(settings_fault(offset, byte), LoadFault::Range, "{offset}");
    }
    assert_eq!(settings_fault(9, 1), LoadFault::LaterFeature);
}

#[test]
fn codes_outside_their_ranges_are_refused() {
    let cases: [(u8, &[u8], usize); 14] = [
        (2, &[8, 4, 0], 0),
        (3, &[4; 25], 0),
        (4, &[4, 0, 0, 0, 0, 0, 0], 0),
        (4, &[0, 2, 0, 0, 0, 0, 0], 1),
        (4, &[0, 0, 0, 0, 0x14, 0, 0], 4),
        (4, &[0, 0, 0, 0, 0, 13, 0], 5),
        (4, &[0, 0, 0, 0, 0, 0, 1], 6),
        (4, &[0, 0, 0, 0, 0, 1, 18], 6),
        (0x11, &[6, 0, 0], 0),
        (0x11, &[0x20, 0, 0], 0),
        (0x12, &[4, 0, 0, 0], 0),
        (0x12, &[0, 0, 2, 0], 2),
        (0x12, &[0, 2, 0, 0, 15], 4),
        (0x13, &[32, 1, 0, 1, 0, 0, 0], 0),
    ];
    for (code, content, offset) in cases {
        assert_fault(code, content, LoadFault::Range, offset);
    }
    let clip = [0, 16, 3, 0, 0];
    for (offset, byte) in [(0, 4), (1, 0), (1, 65), (2, 7), (3, 129), (4, 9)] {
        let mut content = clip;
        content[offset] = byte;
        assert_fault(0x14, &content, LoadFault::Range, offset);
    }
}

#[test]
fn codes_of_connections_and_lanes_outside_their_ranges_are_refused() {
    let connection = [0, 1, 0, 1, 0, 0, 0];
    for (offset, byte) in [
        (1, 0),
        (1, 4),
        (1, 0x14),
        (1, 0x24),
        (2, 4),
        (3, 6),
        (3, 0x24),
        (6, 0x41),
    ] {
        let mut content = connection;
        content[offset] = byte;
        assert_eq!(after_filter(0x13, &content), LoadFault::Range, "{offset}");
    }
    for (offset, byte) in [(0, 8), (1, 6), (3, 3), (4, 3), (5, 1), (6, 1)] {
        let mut content = lane(0, 1, 0);
        content[offset] = byte;
        let clip = clip(&[], &[content]);
        assert_eq!(after_filter(0x14, &clip), LoadFault::Range, "{offset}");
    }
}

#[test]
fn values_outside_their_ranges_are_refused() {
    let value = |number: u8, value: u16| {
        let mut content = vec![1, 3, number + 1];
        content.extend([0xff; 2].repeat(number.into()));
        content.extend(value.to_le_bytes());
        content
    };
    let fault = |number, stored| error(&with(0x11, &value(number, stored))).fault();
    assert!(load(&Image::new(body(&with(0x11, &value(0, 32_768)))).bytes()).is_ok());
    assert_eq!(fault(0, 32_769), LoadFault::Range);
    assert!(load(&Image::new(body(&with(0x11, &value(3, 4)))).bytes()).is_ok());
    assert_eq!(fault(3, 5), LoadFault::Range);
    assert_eq!(fault(3, 256), LoadFault::Range);

    for phantom in [0, 1] {
        let mut hold = lane(0, 1, 0);
        (hold[4], hold[5]) = (phantom, 9);
        let clip = clip(&[], &[hold]);
        assert_eq!(after_filter(0x14, &clip), LoadFault::Range);
    }

    let mut values = lane(0, 1, 0);
    values[7] = 1;
    values.extend(32_769_u16.to_le_bytes());
    let clip = clip(&[], &[values]);
    assert_eq!(after_filter(0x14, &clip), LoadFault::Range);
}

#[test]
fn modules_and_parameters_that_do_not_exist_are_refused() {
    assert_fault(2, &[0, 3, 0], LoadFault::UnknownModule, 1);
    assert_fault(2, &[0, 4, 1, 0, 0], LoadFault::UnknownParameter, 3);
    assert_fault(0x11, &[0, 3, 0], LoadFault::UnknownModule, 1);
    assert_fault(0x11, &[1, 0, 0], LoadFault::UnknownModule, 1);
    assert_fault(0x11, &[1, 4, 1, 0, 0], LoadFault::UnknownParameter, 3);
    assert_fault(0x11, &[0, 1, 2, 0, 0, 0, 0], LoadFault::UnknownParameter, 5);
    assert_fault(0x12, &[0, 4, 0, 0], LoadFault::UnknownModule, 1);
    let connection = [0, 1, 0, 1, 12, 0, 0];
    assert_eq!(after_filter(0x13, &connection), LoadFault::UnknownParameter);
    let empty_place = clip(&[], &[lane(0, 2, 0)]);
    assert_eq!(
        after_filter(0x14, &empty_place),
        LoadFault::UnknownParameter
    );
}

/// The chops of a track with the sampler.
fn chops(content: &[u8]) -> Result<(), (LoadFault, usize)> {
    let mut sections = with(0x11, &[0, 1, 0]);
    sections.push((0x15, content.to_vec()));
    let result = load(&Image::new(body(&sections)).bytes());
    result.map(|_| ()).map_err(|error| {
        let (section, offset) = error.position().unwrap();
        assert_eq!(section, 0x15);
        (error.fault(), usize::from(offset) - 25)
    })
}

#[test]
fn chops_outside_their_limits_are_refused() {
    assert_eq!(chops(&[15, 63, 0xff, 0xfe, 0xff, 0xff, 0xff, 0xff]), Ok(()));
    let range = |offset| Err((LoadFault::Range, offset));
    assert_eq!(chops(&[16, 0, 0, 0, 0, 0, 1, 0]), range(0));
    assert_eq!(chops(&[0, 64, 0, 0, 0, 0, 1, 0]), range(1));
    for (start, end) in [(0, 255), (0, 0), (1, 256), (1000, 999), (0xff_ffff, 0)] {
        let [start, end]: [[u8; 4]; 2] = [start, end].map(u32::to_le_bytes);
        let record = [&[0, 0], &start[..3], &end[..3]].concat();
        assert_eq!(chops(&record), range(5));
    }
    let chop = [3, 0, 0, 0, 0, 0, 1, 0];
    assert_eq!(chops(&chop.repeat(2)), Err((LoadFault::Order, 8)));
    assert_eq!(chops(&chop[..7]), Err((LoadFault::Truncated, 5)));
}

#[test]
fn chops_on_a_track_without_a_sampler_are_refused() {
    let chop = [0, 0, 0, 0, 0, 0, 1, 0];
    let without_modules = error(&with(0x15, &chop));
    let expected = (LoadFault::RefusedChops, Some((0x15, 14)));
    assert_eq!(
        (without_modules.fault(), without_modules.position()),
        expected
    );
    for module in [[0, 0, 0], [0, 7, 0], [1, 4, 0]] {
        let mut sections = with(0x11, &module);
        sections.push((0x15, chop.to_vec()));
        assert_eq!(error(&sections).fault(), LoadFault::RefusedChops);
    }
    let mut sections = with(0x11, &[0, 1, 0]);
    sections.push((0x25, chop.to_vec()));
    assert_eq!(error(&sections).fault(), LoadFault::RefusedChops);
}

#[test]
fn an_instrument_on_too_many_tracks_is_refused() {
    let tracks = |kind, count| {
        let mut sections = vec![(1, SETTINGS.to_vec())];
        sections.extend((1..=count).map(|track| (track << 4 | 1, vec![0, kind, 0])));
        load(&Image::new(body(&sections)).bytes()).map_err(LoadError::fault)
    };
    assert!(tracks(1, 1).is_ok());
    assert_eq!(tracks(1, 2).unwrap_err(), LoadFault::TooManyTracks);
    assert!(tracks(7, 2).is_ok());
    assert_eq!(tracks(7, 3).unwrap_err(), LoadFault::TooManyTracks);
    assert!(tracks(0, 4).is_ok());
}

#[test]
fn a_channel_without_macros_is_refused() {
    static TABLE: [Descriptor; 0] = [];
    static CHANNEL: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(0), &TABLE);
    const CHANNELS: &[&ModuleDescriptor] = &[&CHANNEL];
    let lists = ModuleLists::new().with_channels(CHANNELS);
    let catalogue = Catalogue::new(lists).unwrap();
    let bytes = Image::new(body(&with(0x11, &[5, 0, 0]))).bytes();
    let copy = StoredCopy::read(&bytes).unwrap();
    let error = copy.check(&catalogue, &mut Patch::new()).unwrap_err();
    assert_eq!(error.fault(), LoadFault::RefusedModule);
}

#[test]
fn connections_that_a_patch_refuses_are_refused() {
    let slots = vec![0, 0, 0, 0, 1, 0, 0, 0];
    let connect = |source: u8, target: u8| {
        let mut sections = with(0x12, &slots);
        sections.push((0x13, vec![0, source, 0, target, 1, 0, 0]));
        load(&Image::new(body(&sections)).bytes()).map_err(LoadError::fault)
    };
    assert!(connect(0x20, 0x21).is_ok());
    assert_eq!(
        connect(0x21, 0x20).unwrap_err(),
        LoadFault::RefusedConnection
    );
    let fixed = [0, 1, 0, 1, 7, 0, 0];
    assert_eq!(after_filter(0x13, &fixed), LoadFault::RefusedConnection);
}

#[test]
fn lanes_that_cannot_move_their_parameter_are_refused() {
    let fixed = clip(&[], &[lane(0, 1, 7)]);
    assert_eq!(after_filter(0x14, &fixed), LoadFault::RefusedLane);
    let twice = clip(&[], &[lane(0, 1, 2), lane(4, 1, 2)]);
    assert_eq!(after_filter(0x14, &twice), LoadFault::RefusedLane);
}
