use vave_emulator_runner::{Package, emulator_package};
use vave_kernels::LOG_REGISTER;

const SECTOR: usize = 0x1000;
const BOOT: usize = 0x4000;
const LIMIT: usize = 0xdc000;
const APPLICATION: usize = 0x120;
/// Where `flash.bin` starts in the file, after 20 bytes of the identity.
const FLASH: usize = 0x414;

/// What the tests change before the CRCs are computed, so that only the changed
/// property is wrong.
struct Recipe {
    identity: &'static [u8],
    application: Vec<u8>,
    header: fn(&mut [u8]),
    entry: fn(&mut [u8]),
    further_entry: bool,
    gap: u8,
    /// Changes `flash.bin` before the area is scrambled.
    flash: fn(&mut Vec<u8>),
    head: fn(&mut [u8]),
    file: fn(&mut [u8]),
    /// Changes the area after both records are sealed.
    area: fn(&mut [u8]),
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            identity: b"FM-1_901",
            application: (0..5_000_u32).map(|n| n.to_le_bytes()[0]).collect(),
            header: |_| (),
            entry: |_| (),
            further_entry: false,
            gap: 0xff,
            flash: |_| (),
            head: |_| (),
            file: |_| (),
            area: |_| (),
        }
    }
}

fn crc(bytes: &[u8]) -> [u8; 2] {
    let mut crc = 0_u16;
    for byte in bytes {
        for bit in (0..8).rev() {
            let feedback = (crc >> 15 == 1) != (byte >> bit & 1 == 1);
            crc = crc << 1 ^ if feedback { 0x1021 } else { 0 };
        }
    }
    crc.to_le_bytes()
}

fn scramble(bytes: &mut [u8], key: u16) {
    let mut key = u32::from(key);
    for byte in bytes {
        *byte ^= key.to_le_bytes()[0];
        key <<= 1;
        if key & 0x1_0000 != 0 {
            key ^= 0x1_1021;
        }
    }
}

fn put(bytes: &mut [u8], offset: usize, value: &[u8]) {
    bytes[offset..offset + value.len()].copy_from_slice(value);
}

fn number(value: usize) -> [u8; 4] {
    u32::try_from(value).unwrap().to_le_bytes()
}

fn seal(bytes: &mut [u8]) {
    let sum = crc(&bytes[2..]);
    put(bytes, 0, &sum);
}

fn record(name: &[u8], address: usize, length: usize, attribute: u8, data: &[u8]) -> [u8; 32] {
    let mut record = [0; 32];
    put(&mut record, 2, &crc(data));
    put(&mut record, 4, &number(address));
    put(&mut record, 8, &number(length));
    put(&mut record, 12, &[attribute, 0xff]);
    put(&mut record, 16, name);
    record
}

fn flash(recipe: &Recipe) -> Vec<u8> {
    let end = APPLICATION + recipe.application.len();
    let mut flash = vec![0xff; BOOT + end.next_multiple_of(SECTOR)];
    put(&mut flash, BOOT + APPLICATION, &recipe.application);
    let mut file = record(
        b"app.bin",
        0x120,
        recipe.application.len(),
        0x82,
        &recipe.application,
    );
    (recipe.file)(&mut file);
    seal(&mut file);
    put(&mut flash, BOOT + 0x20, &file);
    let mut head = record(
        b"app_area_head",
        0x0200_0120,
        end,
        0x83,
        &flash[BOOT + 0x20..BOOT + end],
    );
    (recipe.head)(&mut head);
    seal(&mut head);
    put(&mut flash, BOOT, &head);
    (recipe.area)(&mut flash[BOOT..]);
    for (line, bytes) in flash[BOOT..].chunks_mut(32).enumerate() {
        let address = u16::try_from((line * 8) & 0xffff).unwrap();
        scramble(bytes, 0x980f ^ address);
    }
    (recipe.flash)(&mut flash);
    flash
}

fn package(recipe: &Recipe) -> Vec<u8> {
    let flash = flash(recipe);
    let mut entry = [0; 80];
    put(&mut entry, 4, &crc(&flash));
    put(&mut entry, 8, &number(0x400));
    put(&mut entry, 12, &number(flash.len()));
    put(&mut entry, 16, &number(flash.len().next_multiple_of(32)));
    put(&mut entry, 64, b"flash.bin");
    (recipe.entry)(&mut entry);
    scramble(&mut entry, 0xffff);
    let mut list = entry.to_vec();
    if recipe.further_entry {
        let mut entry = [0; 80];
        put(&mut entry, 0, &[101, 0, 1, 0]);
        put(&mut entry, 8, &number(0x400 + flash.len()));
        put(&mut entry, 64, b"res.bin");
        scramble(&mut entry, 0xffff);
        list.extend(entry);
    }
    let mut header = [0; 64];
    put(&mut header, 2, &crc(&list));
    put(&mut header, 4, &number(0x400 + flash.len()));
    header[8] = if recipe.further_entry { 2 } else { 1 };
    put(&mut header, 10, &[4, 0, 0, 2]);
    put(&mut header, 16, b"AC791N");
    (recipe.header)(&mut header);
    seal(&mut header);
    scramble(&mut header, 0xffff);

    let mut image = [&header[..], &list].concat();
    image.resize(0x400, recipe.gap);
    image.extend(flash);
    let mut file = Vec::new();
    for (index, block) in image[..20 * 47].chunks(47).enumerate() {
        let place = u8::try_from(index).unwrap() + 1;
        file.extend(block);
        file.push(
            recipe
                .identity
                .get(index)
                .map_or(0x7d, |letter| letter + place),
        );
    }
    file.extend(&image[20 * 47..]);
    file
}

fn reason(recipe: &Recipe) -> String {
    match Package::parse(&package(recipe)) {
        Ok(package) => panic!("accepted a package that writes {:#x?}", package.written()),
        Err(error) => error.to_string(),
    }
}

#[test]
fn a_package_gives_its_application_and_the_sectors_that_it_writes() {
    let recipe = Recipe::default();
    let package = Package::parse(&package(&recipe)).unwrap();
    assert_eq!(package.application(), recipe.application);
    assert_eq!(package.written(), BOOT..BOOT + 2 * SECTOR);
}

#[test]
fn an_application_may_fill_its_last_sector_and_the_whole_area() {
    for sectors in [1, (LIMIT - BOOT) / SECTOR] {
        let recipe = Recipe {
            application: vec![0x5a; sectors * SECTOR - APPLICATION],
            ..Recipe::default()
        };
        let package = Package::parse(&package(&recipe)).unwrap();
        assert_eq!(package.application(), recipe.application);
        assert_eq!(package.written().end, BOOT + sectors * SECTOR);
    }
}

type Change = fn(&mut Recipe);

fn rejects(cases: &[(Change, &str)]) {
    for (change, expected) in cases {
        let mut recipe = Recipe::default();
        change(&mut recipe);
        let found = reason(&recipe);
        assert!(found.contains(expected), "{found}, expected {expected}");
    }
}

#[test]
fn a_package_with_a_wrong_header_or_list_is_rejected_for_it() {
    rejects(&[
        (|r| r.identity = b"SMK37_901", "does not name the FM-1"),
        (|r| r.identity = b"FM-1_9012", "does not name the FM-1"),
        (|r| r.identity = b"FM-1_903", "does not name the FM-1"),
        (|r| r.further_entry = true, "has 2 entries"),
        (
            |r| r.header = |header| header[2] ^= 1,
            "the list of entries has a wrong CRC",
        ),
        (|r| r.header = |header| header[5] ^= 1, "gives another size"),
        (
            |r| r.header = |header| header[16] = b'B',
            "the header has an unexpected field",
        ),
        (|r| r.gap = 0, "between its list and flash.bin"),
        (
            |r| r.entry = |entry| entry[64] = b'F',
            "not called flash.bin",
        ),
        (
            |r| r.entry = |entry| entry[13] ^= 0x10,
            "does not end with the package",
        ),
        (
            |r| r.entry = |entry| entry[4] ^= 1,
            "flash.bin has a wrong CRC",
        ),
        (
            |r| r.entry = |entry| entry[0] = 101,
            "the entry of flash.bin has an unexpected field",
        ),
        (
            |r| r.entry = |entry| entry[0x14] = 1,
            "the entry of flash.bin has an unexpected field",
        ),
    ]);
}

#[test]
fn a_package_that_covers_other_flash_is_rejected_for_it() {
    rejects(&[
        (
            |r| r.flash = |flash| flash.truncate(BOOT),
            "ends before the application area",
        ),
        (
            |r| r.application = vec![0; LIMIT - BOOT - APPLICATION + 1],
            "ends beyond the application area",
        ),
        (
            |r| r.flash = |flash| flash.truncate(BOOT + SECTOR + 32),
            "ends inside a sector",
        ),
        (
            |r| r.flash = |flash| flash[0] = 0xfe,
            "the boot area of flash.bin is not empty",
        ),
        (
            |r| r.flash = |flash| flash[BOOT - 1] = 0,
            "the boot area of flash.bin is not empty",
        ),
        (
            |r| r.flash = |flash| flash.resize(BOOT + 3 * SECTOR, 0xff),
            "sectors after the application",
        ),
    ]);
}

#[test]
fn a_package_with_a_wrong_record_is_rejected_for_it() {
    rejects(&[
        (
            |r| r.area = |area| area[4] ^= 1,
            "the record app_area_head has a wrong CRC",
        ),
        (
            |r| r.area = |area| area[0x24] ^= 1,
            "the record app.bin has a wrong CRC",
        ),
        (
            |r| r.head = |head| head[11] = 1,
            "app_area_head gives an impossible length",
        ),
        (|r| r.file = |file| file[9] = 0x7f, "app.bin does not fit"),
        (|r| r.application = Vec::new(), "app.bin does not fit"),
        (
            |r| r.file = |file| file[8] -= 1,
            "end at different addresses",
        ),
        (
            |r| r.head = |head| head[2] ^= 1,
            "the application area has a wrong CRC",
        ),
        (
            |r| r.file = |file| file[2] ^= 1,
            "the application has a wrong CRC",
        ),
        (
            |r| r.head = |head| head[4] ^= 0x20,
            "app_area_head has an unexpected field",
        ),
        (
            |r| r.file = |file| file[5] = 2,
            "app.bin has an unexpected field",
        ),
        (
            |r| r.area = |area| area[area.len() - 1] = 0,
            "data after the application",
        ),
        (|r| r.area = add_record, "a further record"),
    ]);
}

/// Adds a record, and corrects the CRC of the area that covers its place.
fn add_record(area: &mut [u8]) {
    let mut further = record(b"VM", 0xe0000, 0x9000, 0x12, &[]);
    seal(&mut further);
    put(area, 0x40, &further);
    let sum = crc(&area[0x20..APPLICATION + 5_000]);
    put(area, 2, &sum);
    seal(&mut area[..0x20]);
}

#[test]
fn an_application_for_the_emulator_is_rejected_under_every_name() {
    let mut application = vec![0x5a; 70_000];
    put(&mut application, 60_001, &LOG_REGISTER.to_le_bytes());
    for identity in [b"FM-1_901", b"FM-1_902"] {
        let found = reason(&Recipe {
            application: application.clone(),
            identity,
            ..Recipe::default()
        });
        assert!(found.contains("log register"), "{found}");
    }
}

#[test]
fn a_changed_byte_or_a_missing_end_is_rejected() {
    let good = package(&Recipe {
        application: vec![0x5a; 100],
        ..Recipe::default()
    });
    let area = FLASH + BOOT;
    let places = (0..FLASH)
        .chain((FLASH..area).step_by(251))
        .chain(area..area + APPLICATION + 100)
        .chain((area..good.len()).step_by(101));
    for place in places {
        let mut bad = good.clone();
        bad[place] ^= 1;
        assert!(Package::parse(&bad).is_err(), "changed byte {place:#x}");
    }
    for length in (0..good.len()).step_by(97).chain([good.len() - 1]) {
        assert!(Package::parse(&good[..length]).is_err(), "length {length}");
    }
    assert!(Package::parse(&[&good[..], &[0xff]].concat()).is_err());
}

#[test]
fn a_package_for_the_emulator_opens_there_and_nowhere_else() {
    let application: Vec<u8> = (0..10_000_u32).map(|number| (number % 251) as u8).collect();
    let file = emulator_package(&application);

    let opened = fm1_soc::fwsc::unpack(&file).unwrap();
    assert_eq!(opened.identity, "EMULATOR");
    let entry = opened.entry("app.bin").unwrap();
    assert_eq!(
        opened.xip[entry.offset..entry.offset + entry.size],
        application
    );
    let error = Package::parse(&file).unwrap_err().to_string();
    assert_eq!(
        error,
        "the package does not name the FM-1 as this project does"
    );

    let mut renamed = file;
    for (place, letter) in (1..).zip(b"FM-1_901") {
        renamed[48 * usize::from(place) - 1] = letter + place;
    }
    let error = Package::parse(&renamed).unwrap_err().to_string();
    assert_eq!(error, "the list of entries has a wrong CRC");
}
