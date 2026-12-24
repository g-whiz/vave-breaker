use vave_project::{NameError, Project, ProjectName};

use crate::raw::{Image, load, stored};

#[test]
fn a_name_has_0_to_12_visible_characters() {
    let cases = [
        ("", Ok(())),
        ("A", Ok(())),
        ("Twelve chars", Ok(())),
        ("a  b", Ok(())),
        ("Thirteen char", Err(NameError::TooLong)),
        (" a", Err(NameError::OuterSpace)),
        ("a ", Err(NameError::OuterSpace)),
        (" ", Err(NameError::OuterSpace)),
        ("a\u{7f}", Err(NameError::Character)),
        ("a\u{1f}b", Err(NameError::Character)),
        ("a\0b", Err(NameError::Character)),
        ("caff\u{e8}", Err(NameError::Character)),
    ];
    for (text, expected) in cases {
        let name = ProjectName::new(text);
        assert_eq!(name.map(|_| ()), expected, "{text:?}");
        if let Ok(name) = name {
            assert_eq!(name.as_str(), text);
        }
    }
}

#[test]
fn every_allowed_character_survives_a_save() {
    let texts = ('!'..='~').map(|character| format!("{character} {character}"));
    for text in texts.chain([String::new(), "Twelve chars".to_owned()]) {
        let mut project = Project::new();
        project.set_name(ProjectName::new(&text).unwrap());
        let loaded = load(&stored(&project)).unwrap();
        assert_eq!(loaded.name().as_str(), text);
    }
}

#[test]
fn a_header_with_an_invalid_name_shows_no_name_and_does_not_load() {
    let names: [&[u8; 12]; 5] = [
        b"\x01\0\0\0\0\0\0\0\0\0\0\0",
        b"a\0b\0\0\0\0\0\0\0\0\0",
        b"\0\0\0\0\0\0\0\0\0\0\0a",
        b" a\0\0\0\0\0\0\0\0\0\0",
        b"Twelve char ",
    ];
    for name in names {
        let mut image = Image::of(&Project::new());
        image.name = *name;
        let bytes = image.bytes();
        let copy = vave_project::StoredCopy::read(&bytes).unwrap();
        assert_eq!(copy.name(), None);
        let error = load(&bytes).unwrap_err();
        assert_eq!(error.fault(), vave_project::LoadFault::Name);
    }
}
