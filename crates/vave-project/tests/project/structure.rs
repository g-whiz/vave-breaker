use std::collections::HashMap;

use vave_project::{LoadFault, Project};

use crate::{
    compare::assert_same,
    faults::SETTINGS,
    random::Random,
    raw::{FULL, Image, SMALL, Section, body, load, load_over, stored},
};

const TRACK_SECTIONS: [u8; 4] = [1, 2, 3, 4];

/// Returns whether to add a fault, so rarely that many projects have none.
fn is_faulty(random: &mut Random) -> bool {
    random.below(2_000) == 0
}

/// Returns a small number, or in rare cases any byte.
fn small(random: &mut Random, limit: usize) -> u8 {
    if is_faulty(random) {
        random.byte()
    } else {
        random.byte_below(limit)
    }
}

fn values(random: &mut Random, count: u8, content: &mut Vec<u8>) {
    content.push(count);
    for _ in 0..count {
        let value = if is_faulty(random) {
            random.below(65_536)
        } else {
            random.item(&[0xffff, 0, 1, 2, 3, 4])
        };
        content.extend(u16::try_from(value).unwrap().to_le_bytes());
    }
}

fn module(random: &mut Random, place: u8) -> Vec<u8> {
    let kinds: &[u8] = match place {
        0 => &[0, 0, 0, 0, 0, 1, 7],
        1 => &[3],
        2 | 3 => &[3, 4],
        4 => &[1],
        _ => &[0],
    };
    let kind = if is_faulty(random) {
        random.byte()
    } else {
        random.item(kinds)
    };
    let mut content = vec![place, kind];
    let count = match (place, kind) {
        (0, 1) => small(random, 2),
        (_, 4) => small(random, 1),
        _ => small(random, 9),
    };
    values(random, count % 16, &mut content);
    content
}

fn shared(random: &mut Random, place: u8) -> Vec<u8> {
    let mut content = vec![place, 4, 0];
    if random.chance(80) {
        content = vec![place, 9];
        let count = small(random, 13) % 16;
        values(random, count, &mut content);
    }
    content
}

fn slot(random: &mut Random, slot: u8) -> Vec<u8> {
    let kind = small(random, 4);
    let mut content = vec![slot, kind, small(random, 2)];
    let count = random.byte_below(3);
    values(random, count, &mut content);
    if kind == 2 {
        content.push(if is_faulty(random) { 15 } else { 16 });
        content.extend([0; 32]);
    }
    content
}

fn connection(random: &mut Random, number: u8) -> Vec<u8> {
    let sources = [1, 2, 3, 0x10, 0x13, 0x20, 0x21, 0x23];
    let source = random.item(&sources);
    let scaling = if random.chance(50) {
        0
    } else {
        random.item(&sources)
    };
    let target = if is_faulty(random) { 0x20 } else { 1 };
    let parameter = random.item(&[0, 1, 2, 4, 5, 6]) ^ small(random, 1);
    vec![
        number,
        source,
        scaling,
        target,
        parameter,
        0,
        small(random, 0x40),
    ]
}

fn clip(random: &mut Random, clip: u8) -> Vec<u8> {
    let steps = 1 + small(random, 64) % 64;
    let mut content = vec![clip, steps, small(random, 7)];
    let on_step: u8 = if is_faulty(random) { 9 } else { 8 };
    let notes = if random.chance(20) {
        128
    } else {
        random.byte_below(40)
    };
    let lanes = random.byte_below(9);
    content.extend([notes, lanes]);
    for number in 0..notes {
        let note = crate::projects::note(number / on_step, number % on_step);
        let mut note = note.to_bytes();
        if is_faulty(random) {
            note[random.place(12)] ^= 1;
        }
        content.extend(note);
    }
    for lane in 0..lanes {
        let number = if is_faulty(random) {
            7
        } else {
            lane + lane / 3
        };
        let phantom_step = random.byte_below(3);
        content.extend([lane, 1, number, small(random, 3), phantom_step, 0, 0]);
        let steps = random.item(&[0, 1, u64::MAX, 1 << 63 | 1 << 20]);
        content.extend(steps.to_le_bytes());
        content.extend([0; 2].repeat(steps.count_ones().try_into().unwrap()));
    }
    content
}

fn chop(random: &mut Random, number: u8) -> Vec<u8> {
    let recording = small(random, 64);
    let length = u8::from(!is_faulty(random));
    vec![number, recording, 0, 0, 9, 0, length, 9]
}

fn records(
    random: &mut Random,
    count: u8,
    share: u32,
    record: impl Fn(&mut Random, u8) -> Vec<u8>,
) -> Vec<u8> {
    let mut content = Vec::new();
    for number in 0..count {
        if random.chance(share) {
            content.extend(record(random, number));
        }
        if is_faulty(random) {
            content.extend(record(random, number));
        }
    }
    content
}

fn section(random: &mut Random, code: u8) -> Section {
    let mut content = match (code >> 4, code & 15) {
        (0, 1) => {
            let mut settings = SETTINGS.to_vec();
            if is_faulty(random) {
                settings[random.place(10)] = random.byte_below(3);
            }
            settings
        }
        (0, 2) => records(random, 8, 50, shared),
        (0, 3) => records(random, 4, 50, |_, number| {
            let mut tuning = vec![0; 25];
            tuning[0] = number;
            tuning
        }),
        (0, 4) => records(random, 4, 50, |random, number| {
            let key = random.byte_below(13);
            let mode = if key == 0 { 0 } else { small(random, 18) };
            vec![
                number,
                0,
                small(random, 2),
                0x10 | small(random, 4),
                0,
                key,
                mode,
            ]
        }),
        (_, 1) => {
            let mut modules = records(random, 1, 50, module);
            modules.extend(module(random, 1));
            modules.extend(records(random, 4, 60, |random, place| {
                module(random, 2 + place)
            }));
            modules
        }
        (_, 2) => records(random, 4, 80, slot),
        (_, 3) => records(random, 32, 40, connection),
        (_, 4) => records(random, 4, 50, clip),
        _ => Vec::new(),
    };
    if is_faulty(random) {
        content.push(0);
    }
    (code, content)
}

/// Adds chops to most tracks with a sampler, and rarely to another one.
fn add_chops(random: &mut Random, sections: &mut Vec<Section>) {
    for track in 1..5 {
        let modules = sections.iter().find(|(code, _)| *code == track << 4 | 1);
        let has_sampler = modules.is_some_and(|(_, content)| content.starts_with(&[0, 1]));
        if has_sampler && random.chance(60) || is_faulty(random) {
            let after = |(code, _): &Section| *code >> 4 > track;
            let place = sections.iter().position(after).unwrap_or(sections.len());
            sections.insert(place, (track << 4 | 5, records(random, 16, 50, chop)));
        }
    }
}

fn random_body(random: &mut Random) -> Vec<u8> {
    let tracks = (1..5).flat_map(|track| TRACK_SECTIONS.map(|section| track << 4 | section));
    let mut codes: Vec<u8> = [1, 2, 3, 4].into_iter().chain(tracks).collect();
    codes.retain(|code| *code == 1 || random.chance(60));
    if random.chance(3) {
        codes.push(random.byte());
    }
    if random.chance(2) {
        let (first, second) = (random.place(codes.len()), random.place(codes.len()));
        codes.swap(first, second);
    }
    let mut sections: Vec<_> = codes.iter().map(|code| section(random, *code)).collect();
    add_chops(random, &mut sections);
    let mut body = body(&sections);
    if random.chance(2) {
        body.truncate(random.place(body.len()));
    }
    if random.chance(1) {
        body[1] = 1;
    }
    body.truncate(15_872);
    body
}

/// Loads random projects over an open one, and returns how many had each fault or none.
fn load_all(open: &Project, seed: u32, count: u32) -> HashMap<Option<LoadFault>, u32> {
    let random = &mut Random::new(seed);
    let mut faults = HashMap::new();
    for _ in 0..count {
        let body = random_body(random);
        let is_empty = body.is_empty();
        let bytes = Image::new(body).bytes();
        let result = match load_over(open, &bytes) {
            Ok(project) => {
                assert_same(&project, &load(&stored(&project)).unwrap());
                None
            }
            Err(error) => {
                let is_truncated = error.fault() == LoadFault::Truncated;
                assert!(error.position().is_some() || is_empty || is_truncated);
                if let Some((section, offset)) = error.position() {
                    assert!(usize::from(offset) <= 15_872, "{section}");
                }
                Some(error.fault())
            }
        };
        *faults.entry(result).or_default() += 1;
    }
    faults
}

#[test]
fn some_random_structures_cause_no_panic() {
    load_all(&FULL, 1, 2_000);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn random_structures_reach_every_fault_of_the_body() {
    let faults = load_all(&SMALL, 2, 300_000);
    let expected = [
        LoadFault::Header,
        LoadFault::Truncated,
        LoadFault::TrailingBytes,
        LoadFault::UnknownSection,
        LoadFault::MissingSection,
        LoadFault::Order,
        LoadFault::Range,
        LoadFault::UnknownModule,
        LoadFault::UnknownParameter,
        LoadFault::TooManyTracks,
        LoadFault::RefusedConnection,
        LoadFault::RefusedLane,
        LoadFault::RefusedChops,
        LoadFault::PoolFull,
        LoadFault::StepFull,
        LoadFault::LaterFeature,
    ];
    for fault in expected.map(Some).into_iter().chain([None]) {
        assert!(
            faults.contains_key(&fault),
            "{fault:?} is not in {faults:?}"
        );
    }
}
