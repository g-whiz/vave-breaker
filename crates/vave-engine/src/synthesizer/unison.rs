use vave_mod::VOICES;

/// Where the oscillators of each voice start in their cycle, for 1 to 4 voices of a note.
///
/// Phases that are spread evenly would cancel the lowest harmonics until the detuning has
/// moved them apart. These keep the power of the fundamental and that of the whole sound
/// near the power that the voices have apart.
const PHASES: [[u32; VOICES]; VOICES] = [
    [0; VOICES],
    [0, 0xb092_8d3f, 0, 0],
    [0, 0x3b95_a785, 0xe02d_489e, 0],
    [0, 0x7642_1a26, 0x62e6_6d42, 0x2796_8f2f],
];

/// What one of the voices that play a note together has to itself.
#[derive(Clone, Copy, Debug)]
pub(super) struct Part {
    phase: u32,
    /// The place between the outer voices, from -1 to 1.
    place: f32,
    gain: f32,
}

impl Part {
    /// Describes the voice `index` of `count`, which is at least 1.
    pub(super) fn new(index: u8, count: u8) -> Self {
        let last = f32::from(count.saturating_sub(1));
        Self {
            phase: PHASES
                .get(usize::from(count.saturating_sub(1)))
                .and_then(|phases| phases.get(usize::from(index)))
                .copied()
                .unwrap_or(0),
            place: if last > 0.0 {
                2.0 * f32::from(index) / last - 1.0
            } else {
                0.0
            },
            gain: match count {
                0 | 1 => 1.0,
                2 => 0.707_106_77,
                3 => 0.577_350_26,
                _ => 0.5,
            },
        }
    }

    pub(super) const fn place(self) -> f32 {
        self.place
    }

    /// Returns the gain that keeps the power of the note, whatever the number of voices.
    pub(super) const fn gain(self) -> f32 {
        self.gain
    }

    /// Returns where both oscillators of the voice start in their cycle.
    pub(super) const fn phase(self) -> u32 {
        self.phase
    }
}
