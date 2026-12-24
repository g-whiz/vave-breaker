use vave_project::{LoadError, LoadFault};

use crate::{
    faults::SETTINGS,
    raw::{Image, Section, body, load},
};

fn fault(sections: Vec<Section>) -> Option<LoadFault> {
    let mut all = vec![(1, SETTINGS.to_vec())];
    all.extend(sections);
    let bytes = Image::new(body(&all)).bytes();
    load(&bytes).err().map(LoadError::fault)
}

/// Clips of all tracks from a function of the number of the clip.
fn clips(count: u8, content: impl Fn(u8) -> Vec<u8>) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for clip in 0..count {
        let code = clip / 4 * 16 + 0x14;
        let mut record = vec![clip % 4, 64, 3, 0];
        record.extend(content(clip));
        match sections.last_mut() {
            Some((last, content)) if *last == code => content.extend(record),
            _ => sections.push((code, record)),
        }
    }
    sections
}

/// Notes with `on_step` of them on a step.
fn notes(count: u8, on_step: u8) -> Vec<u8> {
    let notes = (0..count).map(|number| {
        let note = crate::projects::note(number / on_step, number % on_step);
        note.to_bytes()
    });
    let mut content = vec![count, 0];
    content.extend(notes.flatten());
    content
}

#[test]
fn a_step_holds_8_notes() {
    assert_eq!(fault(clips(1, |_| notes(128, 8))), None);
    assert_eq!(fault(clips(1, |_| notes(9, 9))), Some(LoadFault::StepFull));
}

#[test]
fn all_clips_together_hold_64_chunks_of_notes() {
    let full = |last: u8| {
        clips(5, move |clip| {
            notes(
                match clip {
                    0..=2 => 128,
                    3 => 120,
                    _ => last,
                },
                8,
            )
        })
    };
    assert_eq!(fault(full(0)), None);
    assert_eq!(fault(full(8)), None);
    assert_eq!(fault(full(9)), Some(LoadFault::PoolFull));
}

#[test]
fn a_chunk_with_one_note_counts_as_a_whole() {
    assert_eq!(fault(clips(16, |_| notes(25, 8))), None);
    let one_more = clips(16, |clip| notes(if clip == 15 { 33 } else { 25 }, 8));
    assert_eq!(fault(one_more), Some(LoadFault::PoolFull));
}

/// Lanes with a value on each step in `steps`, for the filters of all tracks.
fn lanes(count: u8, steps: u64) -> Vec<u8> {
    let mut content = vec![0, count];
    for lane in 0..count {
        content.extend([lane, 1, lane + lane / 3, 0, 0, 0, 0]);
        content.extend(steps.to_le_bytes());
        content.extend([0; 2].repeat(steps.count_ones().try_into().unwrap()));
    }
    content
}

fn with_filters(clips: Vec<Section>) -> Vec<Section> {
    let mut sections = clips;
    sections.extend((1..5).map(|track| (track << 4 | 1, vec![1, 3, 0])));
    sections.sort();
    sections
}

#[test]
fn all_clips_together_hold_64_pages_of_values() {
    const FIRST_AND_LAST_STEP: u64 = 1 << 63 | 1;
    let clips = |last: u8| {
        with_filters(clips(5, move |clip| match clip {
            0..=2 => lanes(5, u64::MAX),
            3 => lanes(2, FIRST_AND_LAST_STEP),
            _ => lanes(last, 1),
        }))
    };
    assert_eq!(fault(clips(0)), None);
    assert_eq!(fault(clips(1)), Some(LoadFault::PoolFull));
}

#[test]
fn sixteen_connections_run_per_voice() {
    let connections = |count: u8| {
        let records = (0..count).flat_map(|number| [number, 1, 0, 1, 0, 0, 0]);
        let modules = (0x11, vec![1, 3, 0]);
        vec![modules, (0x13, records.collect())]
    };
    assert_eq!(fault(connections(16)), None);
    assert_eq!(fault(connections(17)), Some(LoadFault::RefusedConnection));
}
