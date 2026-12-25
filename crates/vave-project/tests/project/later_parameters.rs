use core::num::NonZeroU32;

use vave_mod::{
    Curve, Descriptor, InsertIndex, ModuleDescriptor, ModuleKind, Norm, Patch, PatchChange, Place,
    Unit,
};
use vave_project::{
    Catalogue, LoadError, LoadFault, ModuleLists, PLACE_BYTES, Project, ProjectSlot, SharedModule,
    StoredCopy, write_copy,
};
use vave_seq::TrackIndex;

const SHAPES: Curve = Curve::Choices(&["Sine", "Saw", "Square"]);
const PERCENT: Curve = Curve::Linear { min: 0.0, max: 1.0 };

const LEVEL: Descriptor = Descriptor::new(0, "Level", Unit::Percent, PERCENT, Norm::HALF);
const WIDTH: Descriptor = Descriptor::new(2, "Width", Unit::Percent, PERCENT, Norm::HALF);
const DRIVE: Descriptor =
    Descriptor::new(1, "Drive", Unit::Percent, PERCENT, Norm::ONE).added_later();
const SHAPE: Descriptor =
    Descriptor::new(3, "Shape", Unit::None, SHAPES, Norm::for_choice(1, 3)).added_later();

static OLD: ModuleDescriptor = module(&[LEVEL, WIDTH]);
static NEW: ModuleDescriptor = module(&[LEVEL, DRIVE, WIDTH, SHAPE]);

const fn module(table: &'static [Descriptor]) -> ModuleDescriptor {
    ModuleDescriptor::declare(ModuleKind::new(5), table)
}

fn insert() -> Place {
    Place::Insert(InsertIndex::new(0).unwrap())
}

fn catalogue(module: &'static ModuleDescriptor) -> Catalogue {
    let modules = Vec::from([module]).leak();
    let mut shared: [&[_]; 8] = [&[]; 8];
    shared[0] = modules;
    let lists = ModuleLists::new().with_inserts(modules);
    Catalogue::new(lists.with_shared(shared)).unwrap()
}

/// Returns a project with the module as an insert of the first track and in the first shared
/// place.
fn with(module: &'static ModuleDescriptor) -> Project {
    let mut project = Project::new();
    let change = PatchChange::Module(insert(), Some(module));
    let track = TrackIndex::new(0).unwrap();
    project.change_patch(track, &change).unwrap();
    project.shared_mut()[0] = SharedModule::new(module).unwrap();
    project
}

fn set_insert(project: &mut Project, number: u8, value: Norm) {
    let parameter = project.patches()[0].parameter(insert(), number).unwrap();
    let change = PatchChange::Base(parameter, value);
    let track = TrackIndex::new(0).unwrap();
    project.change_patch(track, &change).unwrap();
}

/// Saves a project and loads it with the modules of another firmware.
fn load_with(module: &'static ModuleDescriptor, project: &Project) -> Result<Project, LoadError> {
    let mut bytes = Box::new([0; PLACE_BYTES]);
    let slot = ProjectSlot::new(0).unwrap();
    assert!(write_copy(project, slot, NonZeroU32::MIN, &mut bytes));
    let copy = StoredCopy::read(&bytes).unwrap();
    let mut loaded = Project::new();
    copy.load(&catalogue(module), &mut Patch::new(), &mut loaded)?;
    Ok(loaded)
}

/// Returns the values of a parameter in the insert and in the shared place.
fn values(project: &Project, number: u8) -> [Norm; 2] {
    let patch = &project.patches()[0];
    let insert = patch.base(patch.parameter(insert(), number).unwrap());
    [insert, project.shared()[0].value(number).unwrap()]
}

#[test]
fn a_later_parameter_at_its_default_leaves_a_project_open_to_older_firmware() {
    let mut old = with(&OLD);
    set_insert(&mut old, 2, Norm::ONE);
    old.shared_mut()[0].set(2, Norm::ZERO).unwrap();

    let new = load_with(&NEW, &old).unwrap();
    assert_eq!(values(&new, 1), [Norm::ONE; 2]);
    assert_eq!(values(&new, 3), [Norm::for_choice(1, 3); 2]);

    let again = load_with(&OLD, &new).unwrap();
    assert_eq!(values(&again, 0), [Norm::HALF; 2]);
    assert_eq!(values(&again, 2), [Norm::ONE, Norm::ZERO]);
}

#[test]
fn older_firmware_refuses_a_later_parameter_with_another_value() {
    let other = [(1, Norm::HALF), (3, Norm::for_choice(2, 3))];
    for (number, value) in other {
        let mut insert = with(&NEW);
        set_insert(&mut insert, number, value);
        let mut shared = with(&NEW);
        shared.shared_mut()[0].set(number, value).unwrap();
        for project in [insert, shared] {
            let fault = load_with(&OLD, &project).unwrap_err().fault();
            assert_eq!(fault, LoadFault::UnknownParameter);
            let loaded = load_with(&NEW, &project).unwrap();
            assert_eq!(values(&loaded, number), values(&project, number));
        }
    }
}

#[test]
fn a_first_parameter_is_stored_at_its_default_too() {
    static OTHER_DEFAULT: ModuleDescriptor = module(&[
        Descriptor::new(0, "Level", Unit::Percent, PERCENT, Norm::ONE),
        WIDTH,
    ]);
    let loaded = load_with(&OTHER_DEFAULT, &with(&OLD)).unwrap();
    assert_eq!(values(&loaded, 0), [Norm::HALF; 2]);
}
