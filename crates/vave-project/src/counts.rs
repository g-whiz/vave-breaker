use vave_engine::chops::Chops;
use vave_mod::{
    CHANNEL_PARAMETERS, CONNECTIONS, INSERT_PARAMETERS, INSERTS, INSTRUMENT_PARAMETERS, LANES,
    NOTE_EFFECT_PARAMETERS, SLOT_PARAMETERS, STEPS,
};
use vave_seq::{
    CLIPS, LANE_PAGES, NOTE_CHUNKS, NOTES_PER_CHUNK, Note, OCTAVE, SCENES, STEPS_PER_PAGE, TRACKS,
    USER_TUNINGS,
};

/// The number of projects that the user can keep.
pub const PROJECTS: usize = 4;

/// The number of flash places, one more than projects, so that a save never
/// writes over the only copy of one.
pub const PLACES: usize = PROJECTS + 1;

/// The number of bytes that flash erases at once.
pub const SECTOR_BYTES: usize = 4096;

/// The number of bytes that a store programs at once.
pub const PAGE_BYTES: usize = 256;

/// The number of sectors of a flash place.
pub(crate) const PLACE_SECTORS: usize = 4;

/// The number of bytes of a flash place.
pub const PLACE_BYTES: usize = PLACE_SECTORS * SECTOR_BYTES;

/// The number of pages of a flash place.
pub(crate) const PLACE_PAGES: usize = PLACE_BYTES / PAGE_BYTES;

/// The number of places for modules that all tracks share.
pub const SHARED_PLACES: usize = 8;

/// The largest number of parameters of a shared module.
pub(crate) const SHARED_PARAMETERS: usize = 12;

/// The largest number of characters of a name.
pub(crate) const NAME_BYTES: usize = 12;

/// The first byte of the confirmation.
pub(crate) const CONFIRMATION_START: usize = PAGE_BYTES;

/// The first byte of the body.
pub(crate) const BODY_START: usize = 2 * PAGE_BYTES;

/// The largest number of bytes of a body.
pub const BODY_BYTES: usize = PLACE_BYTES - BODY_START;

/// The number of slots in the format, which leaves room for no others.
pub(crate) const FORMAT_SLOTS: usize = 4;

const _: () = assert!(
    vave_mod::SLOTS == FORMAT_SLOTS,
    "the format and the patch need the same number of slots"
);

pub(crate) const SECTION_HEADER: usize = 4;
pub(crate) const SETTINGS: usize = 10;
pub(crate) const MODULE_RECORD: usize = 3;
pub(crate) const VALUE: usize = 2;
const TUNING_RECORD: usize = 1 + OCTAVE * VALUE;
const SCENE_RECORD: usize = 1 + TRACKS + 2;
pub(crate) const SLOT_RECORD: usize = 4;
pub(crate) const STEP_VALUES: usize = 1 + STEPS * VALUE;
const CONNECTION_RECORD: usize = 7;
pub(crate) const CLIP_RECORD: usize = 5;
pub(crate) const LANE_RECORD: usize = 15;
const CHOP_RECORD: usize = 8;

/// The bytes of the section with every chop of a track.
pub(crate) const CHOPS: usize = SECTION_HEADER + Chops::COUNT * CHOP_RECORD;

const PROJECT_SECTIONS: usize = 4;
const TRACK_SECTIONS: usize = 4;

/// The bytes of a body whose lists are full, without its modules, slots, and chops.
pub(crate) const FULL_LISTS: usize = SETTINGS
    + USER_TUNINGS * TUNING_RECORD
    + SCENES * SCENE_RECORD
    + TRACKS * CONNECTIONS * CONNECTION_RECORD
    + TRACKS * CLIPS * (CLIP_RECORD + LANES * LANE_RECORD)
    + NOTE_CHUNKS * NOTES_PER_CHUNK * Note::BYTES
    + LANE_PAGES * STEPS_PER_PAGE * VALUE
    + (PROJECT_SECTIONS + TRACKS * TRACK_SECTIONS) * SECTION_HEADER;

const fn module_record(parameters: usize) -> usize {
    MODULE_RECORD + parameters * VALUE
}

const _: () = {
    let modules = module_record(INSTRUMENT_PARAMETERS)
        + INSERTS * module_record(INSERT_PARAMETERS)
        + module_record(NOTE_EFFECT_PARAMETERS)
        + module_record(CHANNEL_PARAMETERS);
    let slots = FORMAT_SLOTS * (SLOT_RECORD + SLOT_PARAMETERS * VALUE + STEP_VALUES);
    let shared = SHARED_PLACES * module_record(SHARED_PARAMETERS);
    let largest = FULL_LISTS + TRACKS * (modules + slots) + shared + CHOPS;
    assert!(largest == 14_238, "the largest body has another size");
    assert!(largest <= BODY_BYTES, "the largest body does not fit");
    assert!(
        TRACKS == 4 && CLIPS == 4 && SCENES == 4,
        "the format has room for 4"
    );
};
