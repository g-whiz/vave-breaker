use vave_project::{
    FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PLACES, PageIndex, SectorIndex,
};

use super::{
    Search,
    copies::{BLANK, ZEROED, bytes_of},
    state::{Copy, Label, Part, State},
};

/// The choices of one run. The search repeats an operation with other choices
/// until it has seen all of them.
#[derive(Default)]
pub(super) struct Script {
    pub(super) choices: Vec<(u8, u8)>,
    pub(super) place: usize,
}

impl Script {
    /// Returns a number below `count`, first 0.
    pub(super) fn choose(&mut self, count: u8) -> u8 {
        if self.place == self.choices.len() {
            self.choices.push((0, count));
        }
        let (choice, expected) = self.choices[self.place];
        assert_eq!(count, expected, "a run is not repeatable");
        self.place += 1;
        choice
    }

    /// Returns whether no earlier run has been here.
    pub(super) const fn is_new(&self) -> bool {
        self.place >= self.choices.len()
    }

    /// Moves on to the next run.
    pub(super) fn advance(&mut self) -> bool {
        self.place = 0;
        while let Some((choice, count)) = self.choices.pop() {
            if choice + 1 < count {
                self.choices.push((choice + 1, count));
                return true;
            }
        }
        false
    }
}

pub(super) struct Flash {
    pub(super) search: Search,
    pub(super) state: State,
    pub(super) script: Script,
    /// The contents after a power cut, which end the run in another branch.
    pub(super) cuts: Vec<State>,
    /// What the run may write.
    pub(super) slot: u8,
    pub(super) is_mark: bool,
    pub(super) writes: usize,
    pub(super) have_zeros_failed: bool,
    /// The places whose last erase has failed.
    pub(super) has_failed_erase: [bool; PLACES],
    /// The places whose header holds zeros since the run began.
    pub(super) zeroed: [bool; PLACES],
}

impl Flash {
    pub(super) fn copy(&mut self, place: FlashPlace) -> &mut Option<Copy> {
        &mut self.state.contents[usize::from(place.number())]
    }

    /// Decides whether a write succeeds. `weak` is what the place holds if not.
    pub(super) fn write(
        &mut self,
        place: FlashPlace,
        weak: Option<Copy>,
        is_bad: bool,
    ) -> Result<(), FlashError> {
        self.writes += 1;
        let can_fail = self.search.has_interruption && !self.state.is_spent;
        if can_fail && self.script.is_new() {
            let mut cut = self.state;
            cut.contents[usize::from(place.number())] = weak;
            cut.is_spent = true;
            self.cuts.push(cut);
        }
        if !can_fail && !is_bad {
            return Ok(());
        }
        let readings: Vec<_> = match weak {
            Some(copy) => copy.readings().map(Some).collect(),
            None => vec![None],
        };
        let count = u8::try_from(readings.len()).unwrap();
        let choice = self.script.choose(count + u8::from(!is_bad));
        let reading = if is_bad {
            choice
        } else if choice == 0 {
            return Ok(());
        } else {
            self.state.is_spent = true;
            choice - 1
        };
        *self.copy(place) = readings[usize::from(reading)];
        Err(FlashError::new())
    }

    pub(super) fn bytes(&self, place: FlashPlace) -> &'static [u8; PLACE_BYTES] {
        if self.zeroed[usize::from(place.number())] {
            return &ZEROED;
        }
        self.state.contents[usize::from(place.number())].map_or(&BLANK, bytes_of)
    }

    pub(super) fn erase(
        &mut self,
        place: FlashPlace,
        sector: SectorIndex,
    ) -> Result<(), FlashError> {
        assert_eq!(sector.number(), 0, "a small project needs one sector");
        let is_bad = self.state.bad_place == Some(place.number());
        let weak = self.copy(place).map(Copy::weaken);
        let number = usize::from(place.number());
        self.has_failed_erase[number] = true;
        self.write(place, weak, is_bad)?;
        self.has_failed_erase[number] = false;
        *self.copy(place) = None;
        self.zeroed[usize::from(place.number())] = false;
        Ok(())
    }

    pub(super) fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        let before = *self.copy(place);
        if bytes == &[0; PAGE_BYTES] {
            let result = self.write(place, before.map(Copy::weaken), false);
            self.have_zeros_failed |=
                result.is_err() && self.has_failed_erase[usize::from(place.number())];
            result?;
            self.zeroed[usize::from(place.number())] |= page.number() == 0;
            *self.copy(place) = before.and_then(|copy| match page.number() {
                0 => None,
                _ => Some(Copy {
                    confirmation: Part::Absent,
                    ..copy
                }),
            });
            return Ok(());
        }
        assert!(
            !self.zeroed[usize::from(place.number())],
            "a page is written twice"
        );
        let absent = Copy {
            slot: self.slot,
            sequence: 0,
            label: Label::New,
            is_mark: self.is_mark,
            header: Part::Absent,
            confirmation: Part::Absent,
            body: Part::Solid,
        };
        let (after, weak) = match (page.number(), before) {
            (0, None) if self.is_mark => with_header(absent, bytes),
            (0, Some(copy)) if copy == absent => with_header(copy, bytes),
            (1, Some(copy)) => {
                assert_eq!(copy.header, Part::Solid, "a header has to be complete");
                assert_eq!(copy.confirmation, Part::Absent, "a page is written twice");
                let part = |confirmation| Copy {
                    confirmation,
                    ..copy
                };
                (part(Part::Solid), part(Part::Weak { is_valid: false }))
            }
            (2, None) => (absent, absent),
            _ => panic!("a page is written twice or in another order"),
        };
        self.write(place, Some(weak), false)?;
        *self.copy(place) = Some(after);
        let start = usize::from(page.number()) * PAGE_BYTES;
        assert_eq!(bytes, &bytes_of(after)[start..][..PAGE_BYTES]);
        Ok(())
    }
}

/// Returns the copy with the header in `bytes`, once complete and once weak.
pub(super) fn with_header(copy: Copy, bytes: &[u8; PAGE_BYTES]) -> (Copy, Copy) {
    let sequence = u32::from_le_bytes(*bytes[8..].first_chunk().unwrap());
    let part = |header| Copy {
        sequence: sequence.try_into().unwrap(),
        header,
        ..copy
    };
    (part(Part::Solid), part(Part::Weak { is_valid: false }))
}
