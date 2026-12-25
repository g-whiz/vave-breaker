//! The packages that M-Flasher installs, as far as this project makes them.

use core::{error::Error, fmt, ops::Range};

use crate::machine::holds_log_register;

/// The identities that a package may name, which tell the release build from the
/// test build: the model, and a number that no stock firmware uses.
const IDENTITIES: [&str; 2] = ["FM-1_901", "FM-1_902"];
/// A package starts with this many blocks that each end with a byte of the
/// identity. The rest of the file holds no such bytes.
pub(crate) const IDENTITY_BLOCKS: usize = 20;
pub(crate) const IDENTITY_BLOCK_BYTES: usize = 48;
pub(crate) const IDENTITY_END: u8 = 0x7d;

pub(crate) const HEADER_BYTES: usize = 0x40;
pub(crate) const ENTRY_BYTES: usize = 0x50;
/// The place of `flash.bin` in a package without the identity.
pub(crate) const FLASH_OFFSET: usize = 0x400;
pub(crate) const FLASH_NAME: &[u8] = b"flash.bin";
pub(crate) const LIST_KEY: u16 = 0xffff;

pub(crate) const SECTOR_BYTES: usize = 0x1000;
pub(crate) const BOOT_BYTES: usize = 0x4000;
/// The end of the part of the flash that a build of this project may change.
const APPLICATION_AREA_END: usize = 0xdc000;
pub(crate) const ERASED: u8 = 0xff;

const CHIP_KEY: u16 = 0x980f;
/// The flash controller unscrambles the flash in lines of this length.
const LINE_BYTES: usize = 32;
pub(crate) const RECORD_BYTES: usize = 0x20;
pub(crate) const AREA_NAME: &[u8] = b"app_area_head";
const AREA_ATTRIBUTE: u8 = 0x83;
pub(crate) const APPLICATION_NAME: &[u8] = b"app.bin";
const APPLICATION_ATTRIBUTE: u8 = 0x82;
/// The place of the application after the boot area.
pub(crate) const APPLICATION_OFFSET: usize = 0x120;
const ENTRY_ADDRESS: u32 = 0x0200_0120;

/// The reason why a package was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageError {
    reason: String,
}

impl PackageError {
    fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl Error for PackageError {}

/// A package that writes one application to the application area and nothing
/// else.
///
/// [`Package::parse`] accounts for every byte of the file. A byte belongs to the
/// application, or it has the one value that the format allows there. A package
/// that passes therefore holds no code but the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    identity: &'static str,
    application: Vec<u8>,
    written: Range<usize>,
}

impl Package {
    /// Reads the package in `file`.
    ///
    /// # Errors
    ///
    /// Returns an error if any byte differs from what a package with one
    /// application and no boot area, resource, or signature holds, if the package
    /// would write outside the application area, or if the application holds the
    /// address of the log register, as an image for the emulator does.
    pub fn parse(file: &[u8]) -> Result<Self, PackageError> {
        let (identity, image) = split_identity(file)?;
        let flash = flash_of(&image)?;
        let (boot, area) = flash
            .split_at_checked(BOOT_BYTES)
            .filter(|(_, area)| !area.is_empty())
            .ok_or_else(|| PackageError::new("flash.bin ends before the application area"))?;
        ensure(
            flash.len() <= APPLICATION_AREA_END,
            "flash.bin ends beyond the application area",
        )?;
        ensure(
            flash.len().is_multiple_of(SECTOR_BYTES),
            "flash.bin ends inside a sector",
        )?;
        ensure(is_erased(boot), "the boot area of flash.bin is not empty")?;
        let application = application_of(&unscramble_area(area))?;
        ensure(
            !holds_log_register(&application),
            "the application holds the address of the log register, so it is for the emulator",
        )?;
        Ok(Self {
            identity,
            application,
            written: BOOT_BYTES..flash.len(),
        })
    }

    /// Returns the identity that the package names, `FM-1_901` for a release build
    /// and `FM-1_902` for a test build. Nothing here compares it with the
    /// application.
    #[must_use]
    pub const fn identity(&self) -> &'static str {
        self.identity
    }

    /// Returns the application as the flash window of the chip shows it.
    #[must_use]
    pub fn application(&self) -> &[u8] {
        &self.application
    }

    /// Returns the addresses in the flash that the package covers.
    #[must_use]
    pub fn written(&self) -> Range<usize> {
        self.written.clone()
    }
}

fn ensure(holds: bool, reason: &str) -> Result<(), PackageError> {
    if holds {
        Ok(())
    } else {
        Err(PackageError::new(reason))
    }
}

fn is_erased(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| *byte == ERASED)
}

/// Returns the identity, and the file without its bytes.
fn split_identity(file: &[u8]) -> Result<(&'static str, Vec<u8>), PackageError> {
    let (blocks, rest) = file
        .split_at_checked(IDENTITY_BLOCKS * IDENTITY_BLOCK_BYTES)
        .ok_or_else(|| PackageError::new("the file is too short for a package"))?;
    let mut image = Vec::with_capacity(file.len());
    let mut found = Vec::new();
    for block in blocks.as_chunks::<IDENTITY_BLOCK_BYTES>().0 {
        let [content @ .., last] = block;
        image.extend_from_slice(content);
        found.push(*last);
    }
    image.extend_from_slice(rest);
    let identity = IDENTITIES
        .into_iter()
        .find(|identity| {
            let expected = identity
                .bytes()
                .zip(1..)
                .map(|(letter, place)| letter.wrapping_add(place))
                .chain(core::iter::repeat(IDENTITY_END))
                .take(IDENTITY_BLOCKS);
            found.iter().copied().eq(expected)
        })
        .ok_or_else(|| {
            PackageError::new("the package does not name the FM-1 as this project does")
        })?;
    Ok((identity, image))
}

/// Checks the header and the list of entries, and returns the only entry.
fn flash_of(image: &[u8]) -> Result<&[u8], PackageError> {
    let too_short = || PackageError::new("the package ends before flash.bin");
    let header = image.first_chunk::<HEADER_BYTES>().ok_or_else(too_short)?;
    let header = unscramble(*header, LIST_KEY);
    ensure(
        word(&header, 0) == crc16(&header[2..]),
        "the header has a wrong CRC",
    )?;
    let entries = word(&header, 8);
    if entries != 1 {
        return Err(PackageError::new(format!(
            "the package has {entries} entries, expected flash.bin alone"
        )));
    }
    let list = image[HEADER_BYTES..]
        .first_chunk::<ENTRY_BYTES>()
        .ok_or_else(too_short)?;
    ensure(
        word(&header, 2) == crc16(list),
        "the list of entries has a wrong CRC",
    )?;
    let size = u32::try_from(image.len())
        .map_err(|error| PackageError::new(format!("the package is too long: {error}")))?;
    ensure(
        header[4..8] == size.to_le_bytes(),
        "the header gives another size than the package has",
    )?;
    let mut expected = [0; HEADER_BYTES];
    expected[..10].copy_from_slice(&header[..10]);
    expected[10..14].copy_from_slice(&[4, 0, 0, 2]);
    expected[16..22].copy_from_slice(b"AC791N");
    ensure(header == expected, "the header has an unexpected field")?;

    let flash = image.get(FLASH_OFFSET..).ok_or_else(too_short)?;
    ensure(
        is_erased(&image[HEADER_BYTES + ENTRY_BYTES..FLASH_OFFSET]),
        "the package holds data between its list and flash.bin",
    )?;
    let entry = unscramble(*list, LIST_KEY);
    ensure(
        entry[0x40..].starts_with(FLASH_NAME),
        "the entry is not called flash.bin",
    )?;
    ensure(
        entry[12..16] == (size - 0x400).to_le_bytes(),
        "flash.bin does not end with the package",
    )?;
    ensure(word(&entry, 4) == crc16(flash), "flash.bin has a wrong CRC")?;
    let mut expected = [0; ENTRY_BYTES];
    expected[4..6].copy_from_slice(&entry[4..6]);
    expected[8..12].copy_from_slice(&0x400_u32.to_le_bytes());
    expected[12..16].copy_from_slice(&entry[12..16]);
    expected[16..20].copy_from_slice(&(size - 0x400).next_multiple_of(32).to_le_bytes());
    expected[0x40..0x40 + FLASH_NAME.len()].copy_from_slice(FLASH_NAME);
    ensure(
        entry == expected,
        "the entry of flash.bin has an unexpected field",
    )?;
    Ok(flash)
}

/// Checks the records in front of the application, and returns the application.
/// `area` is the readable content of all sectors after the boot area.
fn application_of(area: &[u8]) -> Result<Vec<u8>, PackageError> {
    let (records, content) = area
        .split_at_checked(APPLICATION_OFFSET)
        .ok_or_else(|| PackageError::new("flash.bin ends before the application"))?;
    let ([head, file, ..], _) = records.as_chunks::<RECORD_BYTES>() else {
        return Err(PackageError::new("flash.bin ends before the application"));
    };
    let area_bytes = length(head, "app_area_head")?;
    let application_bytes = length(file, "app.bin")?;
    let application = content
        .get(..application_bytes)
        .filter(|application| !application.is_empty())
        .ok_or_else(|| PackageError::new("app.bin does not fit into flash.bin"))?;
    ensure(
        area_bytes == APPLICATION_OFFSET + application_bytes,
        "app_area_head and app.bin end at different addresses",
    )?;
    ensure(
        area_bytes.next_multiple_of(SECTOR_BYTES) == area.len(),
        "flash.bin has sectors after the application",
    )?;
    ensure(
        word(head, 2) == crc16(&area[RECORD_BYTES..area_bytes]),
        "the application area has a wrong CRC",
    )?;
    ensure(
        word(file, 2) == crc16(application),
        "the application has a wrong CRC",
    )?;
    let expected = record(AREA_NAME, ENTRY_ADDRESS, AREA_ATTRIBUTE, head);
    ensure(
        *head == expected,
        "the record app_area_head has an unexpected field",
    )?;
    let expected = record(APPLICATION_NAME, 0x120, APPLICATION_ATTRIBUTE, file);
    ensure(
        *file == expected,
        "the record app.bin has an unexpected field",
    )?;
    ensure(
        is_erased(&records[2 * RECORD_BYTES..]),
        "flash.bin holds a further record",
    )?;
    ensure(
        is_erased(&content[application_bytes..]),
        "flash.bin holds data after the application",
    )?;
    Ok(application.to_vec())
}

/// Checks the CRC of a record, and returns the length that it gives.
fn length(record: &[u8; RECORD_BYTES], name: &str) -> Result<usize, PackageError> {
    if word(record, 0) != crc16(&record[2..]) {
        return Err(PackageError::new(format!(
            "the record {name} has a wrong CRC"
        )));
    }
    let [_, _, _, _, _, _, _, _, a, b, c, d, ..] = *record;
    usize::try_from(u32::from_le_bytes([a, b, c, d]))
        .ok()
        .filter(|length| *length <= APPLICATION_AREA_END)
        .ok_or_else(|| PackageError::new(format!("the record {name} gives an impossible length")))
}

/// Returns the only record that is allowed with the CRCs and the length of
/// `found`.
fn record(
    name: &[u8],
    address: u32,
    attribute: u8,
    found: &[u8; RECORD_BYTES],
) -> [u8; RECORD_BYTES] {
    let mut record = [0; RECORD_BYTES];
    record[..4].copy_from_slice(&found[..4]);
    record[4..8].copy_from_slice(&address.to_le_bytes());
    record[8..12].copy_from_slice(&found[8..12]);
    record[12] = attribute;
    record[13] = 0xff;
    record[16..16 + name.len()].copy_from_slice(name);
    record
}

fn word(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

/// Steps the 16-bit shift register that both the CRC and the scrambling use.
fn step(register: u16) -> u16 {
    let shifted = register << 1;
    if register & 0x8000 == 0 {
        shifted
    } else {
        shifted ^ 0x1021
    }
}

pub(crate) fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ u16::from(*byte) << 8, |crc, _| step(crc))
    })
}

/// Undoes the scrambling, which is also how it is applied.
fn unscramble<const N: usize>(mut bytes: [u8; N], key: u16) -> [u8; N] {
    apply_key(&mut bytes, key);
    bytes
}

pub(crate) fn apply_key(bytes: &mut [u8], mut key: u16) {
    for byte in bytes {
        let [low, _] = key.to_le_bytes();
        *byte ^= low;
        key = step(key);
    }
}

/// Returns the application area as the flash controller shows it.
fn unscramble_area(area: &[u8]) -> Vec<u8> {
    scramble_area(area, CHIP_KEY)
}

/// Scrambles an application area for a chip with this key, or undoes it.
pub(crate) fn scramble_area(area: &[u8], key: u16) -> Vec<u8> {
    let mut area = area.to_vec();
    let mut word_address = 0_u16;
    for line in area.chunks_mut(LINE_BYTES) {
        apply_key(line, key ^ word_address);
        word_address = word_address.wrapping_add(8);
    }
    area
}
