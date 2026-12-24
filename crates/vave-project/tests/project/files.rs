use std::{env, fs, path::Path};

use vave_project::{Project, StoredCopy};

use crate::{
    compare::assert_same,
    projects::{largest, typical, varied},
    raw::{Bytes, load, stored},
};

const EMPTY: &[u8] = include_bytes!("files/v1/empty.bin");
const TYPICAL: &[u8] = include_bytes!("files/v1/typical.bin");
const VARIED: &[u8] = include_bytes!("files/v1/varied.bin");
const LARGEST: &[u8] = include_bytes!("files/v1/largest.bin");

/// Returns the flash places of version 1, each with the project that it holds.
pub(crate) fn all() -> Vec<(&'static str, Bytes, Box<Project>)> {
    let entry = |name, file: &[u8], project| {
        let bytes = Bytes::new(file.try_into().unwrap());
        (name, bytes, Box::new(project))
    };
    vec![
        entry("empty", EMPTY, Project::new()),
        entry("typical", TYPICAL, typical()),
        entry("varied", VARIED, varied()),
        entry("largest", LARGEST, largest()),
    ]
}

#[test]
fn the_files_of_version_1_hold_their_projects() {
    for (name, file, project) in all() {
        let copy = StoredCopy::read(&file).unwrap();
        assert!(copy.is_confirmed() && copy.is_intact(), "{name}");
        assert_same(&project, &load(&file).unwrap());
    }
}

/// A change of the format before its release replaces the files with those that a
/// failure of this test writes.
#[test]
fn a_save_gives_the_bytes_of_the_files() {
    let mut changed = Vec::new();
    for (name, file, project) in all() {
        let bytes = stored(&project);
        if bytes != file {
            let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.bin"));
            fs::write(&path, bytes.as_slice()).unwrap();
            changed.push(path);
        }
    }
    assert!(changed.is_empty(), "the bytes are now those in {changed:?}");
}
