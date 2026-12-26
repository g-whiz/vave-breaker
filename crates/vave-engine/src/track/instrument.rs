use vave_mod::{ModuleDescriptor, ModuleKind, Patch, TrackModulation};
use vave_seq::{NoteEnd, NoteStart};

use crate::{
    KIT, Recording, SAMPLER, SYNTHESIZER, TickBuffer, TrackReport, chops::Chops,
    context::TickContext, kit::Kit, sampler::Sampler, synthesizer::Synthesizer, voices::Placement,
};

/// The instrument of a track with its state.
#[expect(
    clippy::large_enum_variant,
    reason = "an instrument lives in its track, because nothing here allocates"
)]
#[derive(Clone, Debug)]
pub(super) enum Instrument {
    /// No instrument. Notes are silent.
    Empty,
    Sampler(Sampler),
    Kit(Kit),
    Synthesizer(Synthesizer),
}

impl Instrument {
    /// Returns whether the engine has an instrument of this kind.
    pub(super) fn is_known(kind: ModuleKind) -> bool {
        [&SAMPLER, &KIT, &SYNTHESIZER]
            .map(ModuleDescriptor::kind)
            .contains(&kind)
    }

    /// Returns whether this is the instrument of `kind`.
    pub(super) fn is(&self, kind: Option<ModuleKind>) -> bool {
        match self {
            Self::Empty => kind.is_none(),
            Self::Sampler(_) => kind == Some(SAMPLER.kind()),
            Self::Kit(_) => kind == Some(KIT.kind()),
            Self::Synthesizer(_) => kind == Some(SYNTHESIZER.kind()),
        }
    }

    /// Puts a new instrument of a kind into this place. An unknown kind gives none.
    ///
    /// The function stays a call, so that its copies on the stack are gone before a tick is
    /// rendered.
    #[inline(never)]
    pub(super) fn replace(&mut self, kind: Option<ModuleKind>, patch: &Patch) {
        const NEW_KIT: Instrument = Instrument::Kit(Kit::new());
        const NEW_SYNTHESIZER: Instrument = Instrument::Synthesizer(Synthesizer::EMPTY);
        if kind == Some(KIT.kind()) {
            *self = NEW_KIT;
        } else if kind == Some(SAMPLER.kind()) {
            *self = Self::Sampler(Sampler::new(patch));
        } else if kind == Some(SYNTHESIZER.kind()) {
            *self = NEW_SYNTHESIZER;
            if let Self::Synthesizer(synthesizer) = self {
                synthesizer.follow(patch);
            }
        } else {
            *self = Self::Empty;
        }
    }

    /// Gives a sampler its chops. Other instruments have none.
    pub(super) fn set_chops(&mut self, chops: &Chops) {
        if let Self::Sampler(sampler) = self {
            sampler.chops_mut().clone_from(chops);
        }
    }

    pub(super) fn note_on(
        &mut self,
        start: NoteStart,
        recordings: &[Recording<'_>],
        modulation: &mut TrackModulation,
    ) -> Placement {
        match self {
            Self::Empty => Placement::Silent,
            Self::Sampler(sampler) => sampler.note_on(start, recordings, modulation),
            Self::Kit(kit) => kit.note_on(start, modulation),
            Self::Synthesizer(synthesizer) => synthesizer.note_on(start, modulation),
        }
    }

    pub(super) fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation) {
        match self {
            Self::Empty => {}
            Self::Sampler(sampler) => sampler.note_off(end, modulation),
            Self::Kit(kit) => kit.note_off(end, modulation),
            Self::Synthesizer(synthesizer) => synthesizer.note_off(end, modulation),
        }
    }

    pub(super) fn render(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        match self {
            Self::Empty => {
                left.fill(0.0);
                right.fill(0.0);
            }
            Self::Sampler(sampler) => sampler.render(context, report, left, right),
            Self::Kit(kit) => kit.render(context, report, left, right),
            Self::Synthesizer(synthesizer) => synthesizer.render(context, report, left, right),
        }
    }

    pub(super) fn finish_tick(&mut self, modulation: &mut TrackModulation) {
        match self {
            Self::Empty => {}
            Self::Sampler(sampler) => sampler.finish_tick(modulation),
            Self::Kit(kit) => kit.finish_tick(modulation),
            Self::Synthesizer(synthesizer) => synthesizer.finish_tick(modulation),
        }
    }
}
