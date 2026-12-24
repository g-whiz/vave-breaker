use crate::SHOWN_PARAMETERS;

/// Something that went wrong in the audio path, which goes on without it.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A note found no voice, or names a chop or a hit that does not exist.
    DroppedNote,
    /// The track refused a change of its patch, so its patch differs from the original.
    RefusedChange,
    /// The patch holds a module of a kind that the engine does not know.
    UnknownModule,
    /// A note plays a recording that is missing or damaged.
    SilentRecording,
    /// A block held a sample that is not finite, so the track fell silent.
    BrokenBlock,
}

impl Fault {
    const COUNT: usize = Self::BrokenBlock as usize + 1;
}

/// What a track tells the screen: its faults, its peaks, and the values of some
/// parameters.
///
/// # Examples
///
/// ```
/// use vave_engine::{Fault, TrackReport};
///
/// let mut report = TrackReport::new();
/// report.record(Fault::DroppedNote);
/// assert_eq!(report.count(Fault::DroppedNote), 1);
/// assert_eq!(report.count(Fault::RefusedChange), 0);
/// ```
#[derive(Clone, Debug)]
pub struct TrackReport {
    counts: [u32; Fault::COUNT],
    peaks: [f32; 2],
    shown: [f32; SHOWN_PARAMETERS],
    shown_count: usize,
}

impl Default for TrackReport {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackReport {
    /// Creates a report without faults and values.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            counts: [0; Fault::COUNT],
            peaks: [0.0; 2],
            shown: [0.0; SHOWN_PARAMETERS],
            shown_count: 0,
        }
    }

    /// Counts a fault. A full counter keeps its value.
    ///
    /// The function is safe to call in the audio path.
    pub fn record(&mut self, fault: Fault) {
        if let Some(count) = self.counts.get_mut(fault as usize) {
            *count = count.saturating_add(1);
        }
    }

    /// Returns how often a fault has happened since the start.
    #[must_use]
    pub fn count(&self, fault: Fault) -> u32 {
        self.counts.get(fault as usize).copied().unwrap_or(0)
    }

    /// Stores the peaks of a block, in place of those of the block before.
    ///
    /// The function is safe to call in the audio path.
    pub fn set_peaks(&mut self, left: &[f32], right: &[f32]) {
        self.peaks = [left, right].map(|samples| {
            let levels = samples.iter().map(|sample| sample.abs());
            levels.fold(0.0, f32::max)
        });
    }

    /// Returns the largest absolute value on the left and on the right in the last block.
    #[must_use]
    pub const fn peaks(&self) -> [f32; 2] {
        self.peaks
    }

    /// Stores the values of the parameters on the screen, in place of the last ones.
    ///
    /// Values after the first [`SHOWN_PARAMETERS`] are ignored. The function is safe to
    /// call in the audio path.
    pub fn set_shown(&mut self, values: impl IntoIterator<Item = f32>) {
        self.shown_count = 0;
        for (place, value) in self.shown.iter_mut().zip(values) {
            *place = value;
            self.shown_count += 1;
        }
    }

    /// Returns the values of the parameters on the screen, in the order in which they
    /// were stored.
    #[must_use]
    pub fn shown(&self) -> &[f32] {
        self.shown.get(..self.shown_count).unwrap_or(&[])
    }
}
