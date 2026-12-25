use vave_mod::{Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, Unit};
use vave_project::{SharedModule, SharedModuleError};

const LEVEL: Descriptor = {
    let curve = Curve::Linear { min: 0.0, max: 1.0 };
    Descriptor::new(0, "Level", Unit::Percent, curve, Norm::HALF)
};

fn module(numbers: impl Iterator<Item = u8>) -> &'static ModuleDescriptor {
    let parameters = numbers.map(|number| {
        Descriptor::new(
            number,
            LEVEL.name(),
            LEVEL.unit(),
            LEVEL.curve(),
            LEVEL.default_value(),
        )
    });
    let table: Vec<_> = parameters.collect();
    let module = ModuleDescriptor::declare(ModuleKind::new(1), table.leak());
    Box::leak(Box::new(module))
}

#[test]
fn a_shared_place_holds_12_parameters() {
    let mut full = SharedModule::new(module(0..12)).unwrap();
    full.set(11, Norm::ONE).unwrap();
    assert_eq!(full.value(11), Some(Norm::ONE));
    let too_large = SharedModule::new(module(0..13));
    assert_eq!(too_large, Err(SharedModuleError::TooLarge));
}

#[test]
fn an_unknown_parameter_changes_nothing() {
    let known = SharedModule::new(module([0, 2].into_iter())).unwrap();
    for (before, number) in [(known, 1), (known, 3), (SharedModule::EMPTY, 0)] {
        let mut module = before;
        let result = module.set(number, Norm::ONE);
        assert_eq!(result, Err(SharedModuleError::UnknownParameter));
        assert_eq!(module.value(number), None);
        assert_eq!(module, before);
    }
}
