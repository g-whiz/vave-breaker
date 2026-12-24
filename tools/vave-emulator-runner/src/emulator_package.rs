//! The package that only the emulator opens.

use crate::package::{
    APPLICATION_NAME, APPLICATION_OFFSET, AREA_NAME, BOOT_BYTES, ENTRY_BYTES, ERASED, FLASH_NAME,
    FLASH_OFFSET, HEADER_BYTES, IDENTITY_BLOCK_BYTES, IDENTITY_BLOCKS, IDENTITY_END, LIST_KEY,
    RECORD_BYTES, SECTOR_BYTES, apply_key, crc16, scramble_area,
};

/// A product that is no FM-1.
const IDENTITY: &str = "EMULATOR";
/// The place of the settings of the chip in the boot area.
const SETTINGS_OFFSET: usize = 0x100;
const SETTINGS_NAME: &[u8] = b"isd_config.ini";
const DIRECTORY_NAME: &[u8] = b"app_dir_head";
const DIRECTORY_ATTRIBUTE: u8 = 0x81;
/// The key that the emulator reads from settings of 32 zeros. The chip of the FM-1 has
/// another one.
const KEY: u16 = 0xffff;

/// Packs `application`, the raw contents of the application flash, for the web version of
/// the emulator.
///
/// The result is not meant for a unit. It names the product `EMULATOR`, the CRCs of its
/// list and of `flash.bin` are wrong, and the application is scrambled with a key that is
/// not the one of the chip. The emulator checks none of these. Nobody has tried to install
/// the result, so they are not shown to stop an installer.
#[must_use]
pub fn emulator_package(application: &[u8]) -> Vec<u8> {
    let area_bytes = APPLICATION_OFFSET + application.len();
    let mut area = vec![ERASED; area_bytes.next_multiple_of(SECTOR_BYTES)];
    area[..RECORD_BYTES].copy_from_slice(&record(AREA_NAME, 0, area_bytes, 0));
    area[RECORD_BYTES..2 * RECORD_BYTES].copy_from_slice(&record(
        APPLICATION_NAME,
        APPLICATION_OFFSET,
        application.len(),
        0,
    ));
    area[APPLICATION_OFFSET..area_bytes].copy_from_slice(application);

    let mut flash = vec![ERASED; BOOT_BYTES];
    flash[SETTINGS_OFFSET..SETTINGS_OFFSET + 34].fill(0);
    let mut settings = record(SETTINGS_NAME, SETTINGS_OFFSET, 34, 0);
    let mut directory = record(DIRECTORY_NAME, BOOT_BYTES, area_bytes, DIRECTORY_ATTRIBUTE);
    directory[14] = 1;
    for (place, record) in (1..).zip([&mut settings, &mut directory]) {
        apply_key(record, LIST_KEY);
        flash[place * RECORD_BYTES..][..RECORD_BYTES].copy_from_slice(record);
    }
    flash.extend(scramble_area(&area, KEY));

    let mut image = vec![ERASED; FLASH_OFFSET];
    let mut entry = [0; ENTRY_BYTES];
    entry[4..6].copy_from_slice(&(!crc16(&flash)).to_le_bytes());
    entry[8..12].copy_from_slice(&bytes_of(FLASH_OFFSET));
    entry[12..16].copy_from_slice(&bytes_of(flash.len()));
    entry[0x40..0x40 + FLASH_NAME.len()].copy_from_slice(FLASH_NAME);
    apply_key(&mut entry, LIST_KEY);
    image[HEADER_BYTES..HEADER_BYTES + ENTRY_BYTES].copy_from_slice(&entry);

    let mut header = [0; HEADER_BYTES];
    header[2..4].copy_from_slice(&(!crc16(&entry)).to_le_bytes());
    header[4..8].copy_from_slice(&bytes_of(FLASH_OFFSET + flash.len()));
    header[8] = 1;
    let crc = crc16(&header[2..]);
    header[..2].copy_from_slice(&crc.to_le_bytes());
    apply_key(&mut header, LIST_KEY);
    image[..HEADER_BYTES].copy_from_slice(&header);
    image.extend(flash);
    with_identity(&image)
}

fn with_identity(image: &[u8]) -> Vec<u8> {
    let (blocks, rest) = image.split_at(IDENTITY_BLOCKS * (IDENTITY_BLOCK_BYTES - 1));
    let marks = (1..)
        .zip(IDENTITY.bytes())
        .map(|(place, letter)| letter.wrapping_add(place))
        .chain(core::iter::repeat(IDENTITY_END));
    let mut file = Vec::with_capacity(image.len() + IDENTITY_BLOCKS);
    for (block, mark) in blocks.chunks(IDENTITY_BLOCK_BYTES - 1).zip(marks) {
        file.extend_from_slice(block);
        file.push(mark);
    }
    file.extend_from_slice(rest);
    file
}

fn record(name: &[u8], offset: usize, length: usize, attribute: u8) -> [u8; RECORD_BYTES] {
    let mut record = [0; RECORD_BYTES];
    record[4..8].copy_from_slice(&bytes_of(offset));
    record[8..12].copy_from_slice(&bytes_of(length));
    record[12] = attribute;
    record[16..16 + name.len()].copy_from_slice(name);
    record
}

/// Returns a length in a file of at most a few MiB as the format stores it.
fn bytes_of(length: usize) -> [u8; 4] {
    u32::try_from(length).unwrap_or(u32::MAX).to_le_bytes()
}
