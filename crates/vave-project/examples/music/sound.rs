use core::error::Error;

use vave_engine::{KIT, kit::model_descriptor};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Curve, Descriptor, Modulator, ModulatorKind,
    ModuleDescriptor, Norm, ParameterIndex, PatchChange, Place, Scope, SlotIndex, Source, Sum,
};
use vave_project::Project;
use vave_seq::TrackIndex;

pub(crate) type Result<T> = core::result::Result<T, Box<dyn Error>>;

/// Returns the value of the parameter `name` for which its curve gives `target`, which is a
/// frequency, a time, a gain factor, or the place of an entry in a list.
pub(crate) fn value(module: &ModuleDescriptor, name: &str, target: f32) -> Result<Norm> {
    Ok(solve(find(module, name)?.curve(), target))
}

fn find<'a>(module: &'a ModuleDescriptor, name: &str) -> Result<&'a Descriptor> {
    let mut parameters = module.parameters().iter();
    let descriptor = parameters.find(|descriptor| descriptor.name() == name);
    Ok(descriptor.ok_or_else(|| format!("the module has no parameter {name}"))?)
}

fn solve(curve: Curve, target: f32) -> Norm {
    if let Curve::Choices(names) = curve {
        let count = u8::try_from(names.len()).unwrap_or(u8::MAX);
        let entry = (0..count).find(|entry| f32::from(*entry) >= target);
        return Norm::for_choice(entry.unwrap_or_default(), count);
    }
    let (mut low, mut high) = (0, Norm::ONE.steps());
    while low < high {
        let middle = low.midpoint(high);
        if curve.apply(Sum::new(Norm::saturating(middle).to_f32())) < target {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    Norm::saturating(low)
}

/// Returns the gain factor for a level in decibels.
pub(crate) fn gain(decibels: f32) -> f32 {
    10_f32.powf(decibels / 20.0)
}

/// Changes the sound of one track.
pub(crate) struct Sound<'a> {
    project: &'a mut Project,
    track: TrackIndex,
    connections: u8,
}

impl<'a> Sound<'a> {
    pub(crate) fn new(project: &'a mut Project, track: TrackIndex) -> Self {
        Self {
            project,
            track,
            connections: 0,
        }
    }

    fn change(&mut self, change: &PatchChange) -> Result<()> {
        Ok(self.project.change_patch(self.track, change)?)
    }

    fn numbered(&self, place: Place, number: u8) -> Result<ParameterIndex> {
        let patch = &self.project.patches()[usize::from(self.track.number())];
        let parameter = patch.parameter(place, number);
        Ok(parameter.ok_or("the place has no such parameter")?)
    }

    /// Returns the parameter with this name of the module in `place`.
    pub(crate) fn parameter(&self, place: Place, name: &str) -> Result<ParameterIndex> {
        let patch = &self.project.patches()[usize::from(self.track.number())];
        let module = match place {
            Place::Slot(slot) => patch.slot(slot).map(|slot| slot.kind().descriptor()),
            _ => patch.module(place),
        };
        let number = find(module.ok_or("the place is empty")?, name)?.number();
        self.numbered(place, number)
    }

    /// Puts `module` into `place` and sets some of its parameters.
    pub(crate) fn module(
        &mut self,
        place: Place,
        module: &'static ModuleDescriptor,
        values: &[(&str, f32)],
    ) -> Result<()> {
        self.change(&PatchChange::Module(place, Some(module)))?;
        for (name, target) in values {
            let parameter = self.parameter(place, name)?;
            let value = value(module, name, *target)?;
            self.change(&PatchChange::Base(parameter, value))?;
        }
        Ok(())
    }

    /// Gives a hit of the drum kit a model with its defaults, apart from `values`.
    pub(crate) fn hit(&mut self, hit: u8, model: &str, values: &[(&str, f32)]) -> Result<()> {
        let sample = &KIT.parameters()[0];
        let Curve::Choices(entries) = sample.curve() else {
            return Err("a hit chooses its sound from a list".into());
        };
        let entry = entries.iter().position(|entry| *entry == model);
        let entry = u8::try_from(entry.ok_or_else(|| format!("no drum model {model}"))?)?;
        let mut parameters = vec![(0, solve(sample.curve(), entry.into()))];
        let shared = [10, 11, 14].map(|number| (number, KIT.parameters()[usize::from(number)]));
        let of_model =
            (0..15).filter_map(|number| Some((number, model_descriptor(entry, number)?)));
        for (number, descriptor) in of_model.chain(shared) {
            let name = descriptor.name().trim_start_matches("1 ");
            let target = values.iter().find(|(wanted, _)| *wanted == name);
            let value = target.map_or(descriptor.default_value(), |(_, target)| {
                solve(descriptor.curve(), *target)
            });
            parameters.push((number, value));
        }
        for (number, value) in parameters {
            let parameter = self.numbered(Place::Instrument, 16 * hit + number)?;
            self.change(&PatchChange::Base(parameter, value))?;
        }
        Ok(())
    }

    pub(crate) fn modulator(
        &mut self,
        slot: SlotIndex,
        kind: ModulatorKind,
        scope: Scope,
        values: &[(&str, f32)],
    ) -> Result<()> {
        self.change(&PatchChange::Slot(slot, Some(Modulator::new(kind, scope))))?;
        for (name, target) in values {
            let parameter = self.parameter(Place::Slot(slot), name)?;
            let value = value(kind.descriptor(), name, *target)?;
            self.change(&PatchChange::Base(parameter, value))?;
        }
        Ok(())
    }

    /// Lets `source` move a parameter by a share of its whole range.
    pub(crate) fn connect(
        &mut self,
        source: Source,
        (place, name): (Place, &str),
        share: f32,
    ) -> Result<()> {
        #[expect(clippy::cast_possible_truncation, reason = "a share lies from -1 to 1")]
        let amount = Amount::new((share * 16_384.0) as i16)?;
        let index = ConnectionIndex::new(self.connections)?;
        self.connections += 1;
        let connection = Connection::new(source, self.parameter(place, name)?, amount);
        self.change(&PatchChange::Connection(index, Some(connection)))
    }
}
