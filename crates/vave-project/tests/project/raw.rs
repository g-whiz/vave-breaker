use core::num::NonZeroU32;
use std::sync::LazyLock;

use vave_mod::Patch;
use vave_project::{
    LoadError, PLACE_BYTES, Project, ProjectName, ProjectSlot, StoredCopy, write_copy,
};
use vave_seq::Edit;

use crate::{
    compare::assert_same,
    modules::CATALOGUE,
    projects::{largest, typical},
};

pub(crate) type Bytes = Box<[u8; PLACE_BYTES]>;

pub(crate) const BODY: usize = 512;

/// The CRC-32 of zlib, by a table.
pub(crate) fn crc(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut index: u32 = 0;
        while index < 256 {
            let mut entry = index;
            let mut bit = 0;
            while bit < 8 {
                entry = if entry & 1 == 1 {
                    entry >> 1 ^ 0xedb8_8320
                } else {
                    entry >> 1
                };
                bit += 1;
            }
            table[index as usize] = entry;
            index += 1;
        }
        table
    };
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        TABLE[usize::from(crc.to_le_bytes()[0] ^ byte)] ^ crc >> 8
    })
}

/// The fields of a flash place, built without the crate.
#[derive(Clone, Debug)]
pub(crate) struct Image {
    pub(crate) magic: [u8; 4],
    pub(crate) version: u16,
    pub(crate) slot: u8,
    pub(crate) reserved: [u8; 5],
    pub(crate) sequence: u32,
    pub(crate) name: [u8; 12],
    pub(crate) body: Vec<u8>,
}

impl Image {
    pub(crate) fn new(body: Vec<u8>) -> Self {
        Self {
            magic: *b"VBPJ",
            version: 1,
            slot: 0,
            reserved: [0; 5],
            sequence: 1,
            name: [0; 12],
            body,
        }
    }

    /// Takes the body of a project.
    pub(crate) fn of(project: &Project) -> Self {
        Self::new(body_of(&stored(project)).to_vec())
    }

    pub(crate) fn bytes(&self) -> Bytes {
        let mut header = self.magic.to_vec();
        header.extend(self.version.to_le_bytes());
        header.extend([self.slot, self.reserved[0]]);
        header.extend(self.sequence.to_le_bytes());
        header.extend(u32::try_from(self.body.len()).unwrap().to_le_bytes());
        header.extend(crc(&self.body).to_le_bytes());
        header.extend(self.name);
        header.extend(&self.reserved[1..]);
        let header_crc = crc(&header).to_le_bytes();
        header.extend(header_crc);
        let mut confirmation = b"VBPC".to_vec();
        confirmation.extend(header_crc);
        let confirmation_crc = crc(&confirmation).to_le_bytes();
        confirmation.extend(confirmation_crc);

        let mut bytes = Box::new([0xff; PLACE_BYTES]);
        bytes[..40].copy_from_slice(&header);
        bytes[256..268].copy_from_slice(&confirmation);
        bytes[BODY..][..self.body.len()].copy_from_slice(&self.body);
        bytes
    }
}

/// Returns the body, whose length the header states.
pub(crate) fn body_of(bytes: &Bytes) -> &[u8] {
    let length = u32::from_le_bytes(*bytes[12..].first_chunk().unwrap());
    &bytes[BODY..][..usize::try_from(length).unwrap()]
}

/// Writes both checksums again after a change of the header or the body.
pub(crate) fn correct(bytes: &mut Bytes) {
    let body = crc(body_of(bytes)).to_le_bytes();
    bytes[16..20].copy_from_slice(&body);
    let header = crc(&bytes[..36]).to_le_bytes();
    bytes[36..40].copy_from_slice(&header);
}

/// Returns the flash place that holds a project in slot 0.
pub(crate) fn stored(project: &Project) -> Bytes {
    let mut bytes = Box::new([0; PLACE_BYTES]);
    let slot = ProjectSlot::new(0).unwrap();
    assert!(
        write_copy(project, slot, NonZeroU32::MIN, &mut bytes),
        "the project is too large"
    );
    bytes
}

/// An open project with full lists.
pub(crate) static FULL: LazyLock<Box<Project>> = LazyLock::new(|| {
    let mut open = Box::new(largest());
    open.edit_song(&Edit::Seed(99)).unwrap();
    *open.settings_mut() = *typical().settings();
    open
});

/// An open project that compares fast, for tests with very many loads.
pub(crate) static SMALL: LazyLock<Box<Project>> = LazyLock::new(|| {
    let mut open = Box::new(Project::new());
    open.set_name(ProjectName::new("Open").unwrap());
    open.edit_song(&Edit::Seed(99)).unwrap();
    open
});

/// Loads a project over a full one.
pub(crate) fn load(bytes: &Bytes) -> Result<Project, LoadError> {
    load_over(&FULL, bytes)
}

/// Loads a project over another one, which has to stay as it is after an error. After a
/// success, nothing of it is left.
pub(crate) fn load_over(before: &Project, bytes: &Bytes) -> Result<Project, LoadError> {
    let copy = StoredCopy::read(bytes).expect("a valid header");
    let mut open = Box::new(before.clone());
    let mut scratch = Patch::new();
    let result = copy.load(&CATALOGUE, &mut scratch, &mut open);
    assert_eq!(copy.check(&CATALOGUE, &mut scratch), result);
    match result {
        Ok(()) => {
            let mut fresh = Box::new(Project::new());
            copy.load(&CATALOGUE, &mut scratch, &mut fresh).unwrap();
            assert_same(&fresh, &open);
            assert_eq!(fresh.patches(), open.patches());
            Ok(*open)
        }
        Err(error) => {
            assert_same(before, &open);
            Err(error)
        }
    }
}

/// A section with its identifier.
pub(crate) type Section = (u8, Vec<u8>);

pub(crate) fn body(sections: &[Section]) -> Vec<u8> {
    let mut body = Vec::new();
    for (code, content) in sections {
        let [low, high] = u16::try_from(content.len()).unwrap().to_le_bytes();
        body.extend([*code, 0, low, high]);
        body.extend(content);
    }
    body
}
