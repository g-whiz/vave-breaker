use core::panic::AssertUnwindSafe;
use std::panic::{catch_unwind, resume_unwind};

use vave_mod::PatchChange;
use vave_project::Project;

use crate::{
    compare::assert_same,
    modules::CATALOGUE,
    projects::{largest, random, typical},
    raw::{body_of, load, stored},
};

/// Checks that a project stays equal, and that a second save gives equal bytes.
fn round_trip(project: &Project) -> usize {
    let bytes = stored(project);
    let loaded = load(&bytes).unwrap();
    assert_same(project, &loaded);
    assert_eq!(bytes, stored(&loaded));
    body_of(&bytes).len()
}

fn round_trips(seeds: core::ops::Range<u32>) {
    for seed in seeds {
        let result = catch_unwind(AssertUnwindSafe(|| round_trip(&random(seed))));
        if let Err(panic) = result {
            println!("the project with the seed {seed} fails");
            resume_unwind(panic);
        }
    }
}

#[test]
fn random_projects_survive_a_round_trip() {
    round_trips(0..500);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn many_random_projects_survive_a_round_trip() {
    round_trips(500..10_500);
}

#[test]
fn an_empty_project_holds_only_its_settings() {
    assert_eq!(round_trip(&Project::new()), 16);
}

#[test]
fn a_typical_project_survives_a_round_trip() {
    let size = round_trip(&typical());
    assert!((2_000..5_000).contains(&size), "{size}");
}

#[test]
fn the_largest_project_has_the_calculated_size() {
    assert_eq!(round_trip(&largest()), CATALOGUE.largest_body());
}

#[test]
fn a_loaded_patch_has_the_seed_of_the_project() {
    let project = load(&stored(&typical())).unwrap();
    for (patch, track) in project.patches().iter().zip(0..) {
        let mut expected = vave_mod::Patch::new();
        let project = project.song().seed();
        expected
            .apply(&PatchChange::Seed { project, track })
            .unwrap();
        assert_eq!(patch.seed(), expected.seed());
    }
}
