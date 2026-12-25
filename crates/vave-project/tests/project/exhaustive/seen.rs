use core::{
    fmt::Write as _,
    hash::{BuildHasher, Hasher},
    sync::atomic::{AtomicBool, Ordering},
};
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::Mutex,
};

use super::state::{Part, State};

pub(super) struct Seen {
    /// The states, each with the one before it.
    pub(super) shards: Vec<Mutex<HashMap<u128, u128, BuildKeyHasher>>>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct BuildKeyHasher;

impl BuildHasher for BuildKeyHasher {
    type Hasher = KeyHasher;

    fn build_hasher(&self) -> KeyHasher {
        KeyHasher(0)
    }
}

pub(super) struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u64((*byte).into());
        }
    }

    fn write_u64(&mut self, value: u64) {
        let mixed = (self.0 ^ value).wrapping_mul(0xd6e8_feb8_6659_fd93);
        self.0 = mixed ^ mixed >> 32;
    }

    fn write_u128(&mut self, value: u128) {
        let [low, high] =
            [value, value >> 64].map(|half| u64::try_from(half & u128::from(u64::MAX)).unwrap());
        self.write_u64(low);
        self.write_u64(high);
        self.write_u64(low.rotate_left(17));
    }
}

impl Seen {
    pub(super) fn new() -> Self {
        Self {
            shards: (0..256).map(|_| Mutex::default()).collect(),
        }
    }

    pub(super) fn add(&self, key: u128, before: u128) -> bool {
        let shard = usize::try_from(BuildKeyHasher.hash_one(key) % 251).unwrap();
        let mut shard = self.shards[shard].lock().unwrap();
        let entry = shard.entry(key);
        let is_new = matches!(entry, Entry::Vacant(_));
        entry.or_insert(before);
        is_new
    }

    pub(super) fn before(&self, key: u128) -> u128 {
        let shard = usize::try_from(BuildKeyHasher.hash_one(key) % 251).unwrap();
        self.shards[shard].lock().unwrap()[&key]
    }

    /// Lists the shortest way to a state.
    pub(super) fn way_to(&self, key: u128) -> String {
        let mut keys = vec![key];
        while self.before(keys[keys.len() - 1]) != keys[keys.len() - 1] {
            keys.push(self.before(keys[keys.len() - 1]));
        }
        let mut text = String::new();
        for key in keys.into_iter().rev() {
            describe(&State::from_key(key), &mut text);
        }
        text
    }
}

pub(super) fn describe(state: &State, text: &mut String) {
    for copy in state.contents {
        let Some(copy) = copy else {
            text.push_str("[-] ");
            continue;
        };
        let part = |part| match part {
            Part::Absent => '-',
            Part::Solid => 'S',
            Part::Weak { is_valid: true } => 'v',
            Part::Weak { is_valid: false } => 'x',
        };
        let slot = char::from(b'A' + copy.slot);
        let parts: String = [copy.header, copy.confirmation, copy.body]
            .map(part)
            .iter()
            .collect();
        let mark = if copy.is_mark { " mark" } else { "" };
        write!(
            text,
            "[{slot}{} {:?}{mark} {parts}] ",
            copy.sequence, copy.label
        )
        .unwrap();
    }
    let empty = state.may_be_empty.map(u8::from);
    writeln!(
        text,
        "memory {} empty {empty:?} spent {} damaged {:?} bad {:?}",
        state.memory, state.is_spent, state.damaged, state.bad_place
    )
    .unwrap();
}

/// Prints the way to a state when its check panics.
pub(super) struct Report<'a> {
    pub(super) seen: &'a Seen,
    pub(super) key: u128,
    pub(super) has_failed: &'a AtomicBool,
    pub(super) is_finished: bool,
}

impl Drop for Report<'_> {
    fn drop(&mut self) {
        if !self.is_finished && !self.has_failed.swap(true, Ordering::Relaxed) {
            println!("the way to the fault:\n{}", self.seen.way_to(self.key));
        }
    }
}
