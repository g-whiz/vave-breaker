use crate::{
    ProjectName, ProjectSlot,
    counts::{BODY_BYTES, NAME_BYTES, PAGE_BYTES},
    crc::Crc,
};

/// The version of the format that this crate writes.
pub const FORMAT_VERSION: u16 = 1;

const HEADER_MAGIC: [u8; 4] = *b"VBPJ";
const CONFIRMATION_MAGIC: [u8; 4] = *b"VBPC";

/// The bytes of the header that its CRC covers.
const COVERED: usize = 36;

/// The beginning of a flash place, which says what the place holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Header {
    pub(crate) version: u16,
    pub(crate) slot: ProjectSlot,
    pub(crate) sequence: u32,
    pub(crate) length: u16,
    pub(crate) body_crc: u32,
    pub(crate) name: [u8; NAME_BYTES],
    pub(crate) reserved: [u8; 5],
    /// The CRC of the header itself.
    pub(crate) crc: u32,
}

impl Header {
    /// Creates a header of the present version.
    pub(crate) const fn new(
        slot: ProjectSlot,
        sequence: u32,
        (length, body_crc): (u16, u32),
        name: &ProjectName,
    ) -> Self {
        let mut header = Self {
            version: FORMAT_VERSION,
            slot,
            sequence,
            length,
            body_crc,
            name: *name.bytes(),
            reserved: [0; 5],
            crc: 0,
        };
        header.crc = Crc::of(&header.covered());
        header
    }

    /// Returns the same header with another sequence number and another CRC of the body.
    pub(crate) const fn completed(self, sequence: u32, body_crc: u32) -> Self {
        let mut header = Self {
            sequence,
            body_crc,
            ..self
        };
        header.crc = Crc::of(&header.covered());
        header
    }

    /// Reads a header, or returns `None` when no valid one starts there.
    pub(crate) fn read(page: &[u8]) -> Option<Self> {
        let (covered, rest) = page.split_first_chunk::<COVERED>()?;
        let crc = u32::from_le_bytes(*rest.first_chunk()?);
        if !covered.starts_with(&HEADER_MAGIC) || Crc::of(covered) != crc {
            return None;
        }
        let [_, _, _, _, v0, v1, slot, r0, rest @ ..] = *covered;
        let [s0, s1, s2, s3, l0, l1, l2, l3, c0, c1, c2, c3, rest @ ..] = rest;
        let [
            n0,
            n1,
            n2,
            n3,
            n4,
            n5,
            n6,
            n7,
            n8,
            n9,
            n10,
            n11,
            r1,
            r2,
            r3,
            r4,
        ] = rest;
        let header = Self {
            version: u16::from_le_bytes([v0, v1]),
            slot: ProjectSlot::new(slot).ok()?,
            sequence: u32::from_le_bytes([s0, s1, s2, s3]),
            length: u16::try_from(u32::from_le_bytes([l0, l1, l2, l3])).ok()?,
            body_crc: u32::from_le_bytes([c0, c1, c2, c3]),
            name: [n0, n1, n2, n3, n4, n5, n6, n7, n8, n9, n10, n11],
            reserved: [r0, r1, r2, r3, r4],
            crc,
        };
        let is_valid =
            header.version != 0 && header.sequence != 0 && usize::from(header.length) <= BODY_BYTES;
        is_valid.then_some(header)
    }

    /// Returns the page that holds the header.
    pub(crate) fn page(&self) -> [u8; PAGE_BYTES] {
        page([&self.covered(), &self.crc.to_le_bytes()])
    }

    /// Returns the page that confirms the header.
    pub(crate) fn confirmation(&self) -> [u8; PAGE_BYTES] {
        let covered = self.confirmed();
        page([&covered, &Crc::of(&covered).to_le_bytes()])
    }

    /// Returns whether `page` confirms the header. What follows the
    /// confirmation there has no meaning.
    pub(crate) fn is_confirmed_by(&self, page: &[u8]) -> bool {
        let covered = self.confirmed();
        page.strip_prefix(&covered)
            .is_some_and(|rest| rest.starts_with(&Crc::of(&covered).to_le_bytes()))
    }

    fn confirmed(&self) -> [u8; 8] {
        let [m0, m1, m2, m3] = CONFIRMATION_MAGIC;
        let [c0, c1, c2, c3] = self.crc.to_le_bytes();
        [m0, m1, m2, m3, c0, c1, c2, c3]
    }

    const fn covered(&self) -> [u8; COVERED] {
        let [m0, m1, m2, m3] = HEADER_MAGIC;
        let [v0, v1] = self.version.to_le_bytes();
        let [s0, s1, s2, s3] = self.sequence.to_le_bytes();
        let [l0, l1] = self.length.to_le_bytes();
        let [c0, c1, c2, c3] = self.body_crc.to_le_bytes();
        let [n0, n1, n2, n3, n4, n5, n6, n7, n8, n9, n10, n11] = self.name;
        let [r0, r1, r2, r3, r4] = self.reserved;
        [
            m0,
            m1,
            m2,
            m3,
            v0,
            v1,
            self.slot.number(),
            r0,
            s0,
            s1,
            s2,
            s3,
            l0,
            l1,
            0,
            0,
            c0,
            c1,
            c2,
            c3,
            n0,
            n1,
            n2,
            n3,
            n4,
            n5,
            n6,
            n7,
            n8,
            n9,
            n10,
            n11,
            r1,
            r2,
            r3,
            r4,
        ]
    }
}

/// Returns a page that starts with `parts` and is blank after them.
fn page(parts: [&[u8]; 2]) -> [u8; PAGE_BYTES] {
    let mut page = [0xff; PAGE_BYTES];
    let bytes = parts.into_iter().flatten();
    for (entry, byte) in page.iter_mut().zip(bytes) {
        *entry = *byte;
    }
    page
}
