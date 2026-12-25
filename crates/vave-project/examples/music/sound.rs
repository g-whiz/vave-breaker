use core::error::Error;

use vave_engine::{KIT, kit::model_descriptor};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Curve, Descriptor, Modulator, ModulatorKind,
    ModuleDescriptor, Norm, ParameterIndex, PatchChange, Place, Scope, SlotIndex, Source, Sum,
};
use vave_project::Project;
use vave_seq::TrackIndex;

pub(crate) type Result<T> = core::result::Result<T, Box<dyn Error>>;

/// Returns the number of the parameter `name`, and the value for which its curve gives
/// `target`, which is a frequency, a time, a gain factor, or the place of an entry in a list.
pub(crate) fn value(module: &ModuleDescriptor, name: &str, target: f32) -> Result<(u8, Norm)> {
    let descriptor = find(module, name)?;
    Ok((descriptor.number(), solve(descriptor, target)?))
}

fn find<'a>(module: &'a ModuleDescriptor, name: &str) -> Result<&'a Descriptor> {
    let mut parameters = module.parameters().iter();
    let descriptor = parameters.find(|descriptor| descriptor.name() == name);
    Ok(descriptor.ok_or_else(|| format!("the module has no parameter {name}"))?)
}

/// Returns the smallest value for which the curve of a parameter reaches `target`.
fn solve(descriptor: &Descriptor, target: f32) -> Result<Norm> {
    let curve = descriptor.curve();
    let out_of_range = || format!("{} does not reach {target}", descriptor.name());
    if let Curve::Choices(names) = curve {
        let count = u8::try_from(names.len())?;
        let mut entries = (0..count).filter(|_| target >= 0.0);
        let entry = entries.find(|entry| f32::from(*entry) >= target);
        return Ok(Norm::for_choice(entry.ok_or_else(out_of_range)?, count));
    }
    let [lowest, highest] = [Norm::ZERO, Norm::ONE].map(|end| curve.apply(Sum::new(end.to_f32())));
    if !(lowest..=highest).contains(&target) {
        return Err(out_of_range().into());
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
    Ok(Norm::saturating(low))
}

/// Returns the parameters of a hit of the drum kit, each with its name without the number of
/// the hit.
fn hit_parameters(hit: u8) -> impl Iterator<Item = (&'static str, &'static Descriptor)> {
    let prefix = format!("{} ", hit + 1);
    let parameters = KIT.parameters().iter();
    parameters.filter_map(move |entry| Some((entry.name().strip_prefix(&prefix)?, entry)))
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
            let (_, value) = value(module, name, *target)?;
            self.change(&PatchChange::Base(parameter, value))?;
        }
        Ok(())
    }

    /// Gives a hit of the drum kit a model with its defaults, apart from `values`.
    pub(crate) fn hit(&mut self, hit: u8, model: &str, values: &[(&str, f32)]) -> Result<()> {
        let sample = hit_parameters(hit).find(|(name, _)| *name == "Sample");
        let (_, sample) = sample.ok_or_else(|| format!("the kit has no hit {hit}"))?;
        let Curve::Choices(entries) = sample.curve() else {
            return Err("a hit chooses its sound from a list".into());
        };
        let entry = entries.iter().position(|entry| *entry == model);
        let entry = u8::try_from(entry.ok_or_else(|| format!("no drum model {model}"))?)?;

        let mut parameters = vec![(sample.number(), solve(sample, entry.into())?)];
        let mut unused: Vec<_> = values.iter().map(|(name, _)| *name).collect();
        for (name, of_kit) in hit_parameters(hit) {
            let of_model = model_descriptor(entry, of_kit.number() - sample.number());
            let (name, descriptor) = match &of_model {
                Some(descriptor) => (descriptor.name(), descriptor),
                None if ["Level", "Pan", "Choke"].contains(&name) => (name, of_kit),
                None => continue,
            };
            let target = values.iter().find(|(wanted, _)| *wanted == name);
            let value = target.map_or(Ok(descriptor.default_value()), |(_, target)| {
                solve(descriptor, *target)
            })?;
            unused.retain(|wanted| *wanted != name);
            parameters.push((of_kit.number(), value));
        }
        if !unused.is_empty() {
            return Err(format!("{model} has no parameters {unused:?}").into());
        }
        for (number, value) in parameters {
            let parameter = self.numbered(Place::Instrument, number)?;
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
            let (_, value) = value(kind.descriptor(), name, *target)?;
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

#[cfg(test)]
mod tests {
    use vave_engine::{FILTER, MIXER};

    use super::*;

    #[test]
    fn a_target_outside_the_range_is_refused() -> Result<()> {
        assert_eq!(value(&MIXER, "Mute 2", 1.0)?.1, Norm::for_choice(1, 2));
        for (module, name, target) in [
            (&MIXER, "Mute 2", 2.0),
            (&MIXER, "Mute 2", -1.0),
            (&FILTER, "Cutoff", 1.0),
            (&FILTER, "Cutoff", 1e6),
        ] {
            assert!(value(module, name, target).is_err(), "{name} {target}");
        }
        Ok(())
    }

    #[test]
    fn a_hit_refuses_a_name_that_its_model_does_not_have() -> Result<()> {
        let mut project = Project::new();
        let mut sound = Sound::new(&mut project, TrackIndex::new(0)?);
        sound.module(Place::Instrument, &KIT, &[])?;
        sound.hit(2, "808 cymbal", &[("Tail decay", 3.0), ("Pan", 0.3)])?;
        assert!(sound.hit(2, "808 cymbal", &[("Tail dekay", 3.0)]).is_err());
        assert!(sound.hit(8, "808 cymbal", &[]).is_err());
        Ok(())
    }
}
