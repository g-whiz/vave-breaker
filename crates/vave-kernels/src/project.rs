mod content;
mod store;

use core::num::NonZeroU32;

use vave_mod::Patch;
use vave_project::{
    CATALOGUE, LoadError, PLACE_BYTES, Project, ProjectSlot, StoredCopy, write_copy,
};

use crate::{Digest, Event, Memory, random::Random};

use content::{LARGEST, fill};

pub(crate) use store::{State as StoreState, run_faults, run_largest, run_usual};

const SEQUENCE: NonZeroU32 = NonZeroU32::MIN.saturating_add(76);

const DAMAGED_COPIES: u32 = 20;
const CORRECTED_COPIES: u32 = 80;

/// The first byte of the body in a copy, and the places of its length and checksum
/// and of the checksum of the header.
const BODY: usize = 512;
const LENGTH: usize = 12;
const BODY_CRC: usize = 16;
const HEADER_CRC: usize = 36;

/// A project and the bytes of its copy.
#[derive(Clone, Debug)]
pub(crate) struct State {
    project: Project,
    scratch: Patch,
    copy: [u8; PLACE_BYTES],
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            project: Project::new(),
            scratch: Patch::new(),
            copy: [0; PLACE_BYTES],
        }
    }

    /// Writes the copy and emits a digest of its bytes.
    fn save(&mut self, emit: &mut dyn FnMut(u32)) {
        let is_written = ProjectSlot::new(3)
            .is_ok_and(|slot| write_copy(&self.project, slot, SEQUENCE, &mut self.copy));
        emit(u32::from(is_written));
        let mut digest = Digest::new();
        let (words, _) = self.copy.as_chunks::<4>();
        for word in words {
            digest.add(u32::from_le_bytes(*word));
        }
        emit(digest.value());
    }

    /// Changes a byte of the body and both checksums, and emits the result of a check.
    /// Then it puts the old bytes back.
    fn check_corrected(&mut self, length: u32, random: &mut Random, emit: &mut dyn FnMut(u32)) {
        let place = random.word() % length.max(1);
        let place = BODY + usize::try_from(place).unwrap_or(0);
        let header: Option<[u8; HEADER_CRC + 4]> = self.copy.first_chunk().copied();
        let Some(entry) = self.copy.get_mut(place) else {
            return;
        };
        let byte = core::mem::replace(entry, random.word().to_le_bytes()[0]);
        let length = usize::try_from(length).unwrap_or(0);
        let body = self.copy.get(BODY..).and_then(|body| body.get(..length));
        self.put(BODY_CRC, crc(body.unwrap_or_default()));
        self.put(
            HEADER_CRC,
            crc(self.copy.get(..HEADER_CRC).unwrap_or_default()),
        );
        let copy = StoredCopy::read(&self.copy);
        let result = copy.map(|copy| copy.check(&CATALOGUE, &mut self.scratch));
        emit(result.map_or(u32::MAX, result_word));
        if let Some(entry) = self.copy.get_mut(place) {
            *entry = byte;
        }
        if let (Some(entry), Some(header)) = (self.copy.first_chunk_mut(), header) {
            *entry = header;
        }
    }

    fn put(&mut self, place: usize, word: u32) {
        if let Some(entry) = self.copy.get_mut(place..).and_then(<[u8]>::first_chunk_mut) {
            *entry = word.to_le_bytes();
        }
    }

    /// Replaces the project with the one of the copy, and emits the result.
    fn load(&mut self, emit: &mut dyn FnMut(u32)) {
        let result = StoredCopy::read(&self.copy)
            .map(|copy| copy.load(&CATALOGUE, &mut self.scratch, &mut self.project));
        emit(result.map_or(u32::MAX, result_word));
    }
}

/// Returns the CRC-32 of zlib.
fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            crc >> 1 ^ 0xedb8_8320 & (crc & 1).wrapping_neg()
        })
    })
}

/// Returns 0 for a success, and the section and the offset of a fault.
fn result_word(result: Result<(), LoadError>) -> u32 {
    match result.map_err(LoadError::position) {
        Ok(()) => 0,
        Err(None) => 1,
        Err(Some((section, offset))) => u32::from(section) << 16 | u32::from(offset),
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

/// Saves a project, loads the copy, and saves the project again. Then it checks
/// copies with a wrong bit, which their checksums show, and copies with a wrong byte
/// and corrected checksums, which only the checks of the records can refuse.
pub(crate) fn run(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let state: &mut State = memory.start().state;
    let emit = &mut |word| emit(Event::Result(word));
    let mut random = Random::new();
    emit(fill(&mut state.project, &LARGEST, &mut random));
    state.save(emit);
    state.load(emit);
    state.save(emit);
    for _ in 0..DAMAGED_COPIES {
        let place = usize::from(random.below(255)) * 16 + usize::from(random.below(16));
        let Some(entry) = state.copy.get_mut(place) else {
            continue;
        };
        let byte = *entry;
        *entry ^= 1 << random.below(8);
        let copy = StoredCopy::read(&state.copy);
        let result = copy.map(|copy| copy.check(&CATALOGUE, &mut state.scratch));
        emit(result.map_or(u32::MAX, result_word));
        if let Some(entry) = state.copy.get_mut(place) {
            *entry = byte;
        }
    }
    let length = state.copy.get(LENGTH..).and_then(<[u8]>::first_chunk);
    let length = length.map_or(0, |bytes| u32::from_le_bytes(*bytes));
    for _ in 0..CORRECTED_COPIES {
        state.check_corrected(length, &mut random, emit);
    }
    state.load(emit);
}
