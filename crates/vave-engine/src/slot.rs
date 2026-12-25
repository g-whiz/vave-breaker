//! The slot for an insert effect, which changes its effect while the track plays.

use core::mem;

use vave_dsp::Crossfade;
use vave_mod::{InsertIndex, ModuleDescriptor, ModuleKind, Place};

use crate::{
    Fault, INSERT_SLOT_BYTES, TickBuffer, TrackReport,
    context::TickContext,
    insert::{Insert, ON},
};

/// One of the places of a track for an insert effect.
///
/// The slot follows the patch of the track. When the patch gets another kind of effect, or
/// `On` changes, the old and the new effect process the same signal, and the output moves
/// from one to the other over [`Crossfade::FRAMES`] frames. A new equalizer first processes
/// the signal for as many frames without being heard. The old effect keeps the parameters
/// that it had. A change during this time waits until it is over, and then only the newest
/// one counts. An effect that is off costs nothing.
///
/// # Examples
///
/// ```
/// use vave_engine::{DISTORTION, TrackReport, context::TickContext, slot::InsertSlot};
/// use vave_mod::{InsertIndex, Norm, PatchChange, Place, SongPosition, TrackModulation};
///
/// let index = InsertIndex::new(0)?;
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(Place::Insert(index), Some(&DISTORTION)))?;
/// let drive = modulation.patch().parameter(Place::Insert(index), 1);
/// modulation.apply(&PatchChange::Base(drive.ok_or("no drive")?, Norm::ONE))?;
/// modulation.tick(SongPosition::START);
///
/// let mut slot = InsertSlot::new(index);
/// let mut report = TrackReport::new();
/// let context = TickContext::new(&modulation, &[], 0.0);
/// let (mut left, mut right) = ([0.1; 32], [-0.1; 32]);
/// slot.process(&context, &mut report, &mut left, &mut right);
/// assert_eq!((left[31], right[31]), (1.0, -1.0));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct InsertSlot {
    index: InsertIndex,
    present: Insert,
    leaving: Option<Leaving>,
    /// The kind of the module in the patch, if the engine does not know it.
    unknown: Option<ModuleKind>,
    is_started: bool,
}

#[derive(Clone, Debug)]
struct Leaving {
    insert: Insert,
    /// The ticks until the fade begins.
    waiting: u8,
    fade: Crossfade,
}

const _: () = assert!(
    size_of::<InsertSlot>() <= INSERT_SLOT_BYTES,
    "a slot keeps to its share of the memory of a track"
);

impl InsertSlot {
    /// Creates a slot that takes the effect of the patch in its first tick, without a
    /// change from the plain signal.
    #[must_use]
    pub const fn new(index: InsertIndex) -> Self {
        Self {
            index,
            present: Insert::Empty,
            leaving: None,
            unknown: None,
            is_started: false,
        }
    }

    /// Forgets every effect and takes that of the patch in the next tick, like a new slot.
    ///
    /// A module that the engine does not know is not counted again.
    pub(crate) const fn restart(&mut self) {
        *self = Self {
            unknown: self.unknown,
            ..Self::new(self.index)
        };
    }

    /// Sends the next tick of both channels through the effect.
    ///
    /// `context` holds the modulation after its tick. The samples have to be finite. A
    /// module of a kind that the engine does not know has no effect and counts one
    /// [`Fault::UnknownModule`]. The function is safe to call in the audio path.
    pub fn process(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        let wanted = self.wanted(context, report);
        if !self.is_started {
            self.is_started = true;
            self.present = Insert::new(wanted, context, Place::Insert(self.index));
        } else if self.present.is(wanted) {
            self.present.set(context);
        } else if self.leaving.is_none() {
            let next = Insert::new(wanted, context, Place::Insert(self.index));
            self.leaving = Some(Leaving {
                waiting: next.warm_up_ticks(),
                insert: mem::replace(&mut self.present, next),
                fade: Crossfade::new(),
            });
        }
        let Some(Leaving {
            insert,
            waiting,
            fade,
        }) = &mut self.leaving
        else {
            self.present.process(left, right);
            return;
        };
        let mut old = [*left, *right];
        let [old_left, old_right] = &mut old;
        insert.process(old_left, old_right);
        self.present.process(left, right);
        if *waiting > 0 {
            *waiting -= 1;
            [*left, *right] = old;
            return;
        }
        fade.process(&old, left, right);
        if fade.is_over() {
            self.leaving = None;
        }
    }

    /// Returns the kind of the effect that the patch asks for, or `None` for no effect.
    fn wanted(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
    ) -> Option<ModuleKind> {
        let (patch, place) = (context.modulation().patch(), Place::Insert(self.index));
        let kind = patch.module(place).map(ModuleDescriptor::kind);
        let unknown = kind.filter(|kind| !Insert::is_known(*kind));
        if unknown.is_some() && unknown != self.unknown {
            report.record(Fault::UnknownModule);
        }
        self.unknown = unknown;
        if unknown.is_some() {
            return None;
        }
        let is_on = context
            .modulation()
            .track_value(patch.parameter(place, ON)?)
            < 0.5;
        is_on.then_some(kind).flatten()
    }
}
