use std::{env, fs, path::Path};

use vave_mod::{
    Access, Curve, Descriptor, ModulatorKind, ModuleDescriptor, ModuleKind, Norm, NoteValue, Unit,
};
use vave_project::{CATALOGUE, FORMAT_VERSION, Instrument};

/// What the projects of version 1 rely on, one fact in each line.
const RECORDED: &str = include_str!("files/v1/identifiers.txt");

/// A place that belongs to no track, so no lane and no connection reaches it.
const SHARED: &str = "shared place";

static LOW_HIGH: [&str; 2] = ["Low", "High"];

static MODULE: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(1), &PARAMETERS);
static PARAMETERS: [Descriptor; 3] = [
    parameter(0, "Type", Curve::Choices(&LOW_HIGH)).with_access(Access::AutomatedOnly),
    parameter(1, "Attack", Curve::Square { max: 8.0 }),
    parameter(2, "Release", Curve::Square { max: 8.0 }),
];

const fn parameter(number: u8, name: &'static str, curve: Curve) -> Descriptor {
    Descriptor::new(number, name, Unit::None, curve, Norm::ZERO)
}

fn module(kind: u8, parameters: &[Descriptor]) -> ModuleDescriptor {
    ModuleDescriptor::declare(ModuleKind::new(kind), parameters.to_vec().leak())
}

fn describe_instrument(instrument: &Instrument) -> Vec<String> {
    let mut lines = describe("instrument", instrument.module(), RECORDED);
    let name = lines[0].clone();
    lines.extend((1..=instrument.tracks()).map(|count| format!("{name} on {count} of 4 tracks")));
    if instrument.has_chops() {
        lines.push(format!("{name} with chops"));
    }
    lines
}

/// Returns ascending numbers as ranges, such as `0-6, 8-11`.
fn ranges(numbers: &[u8]) -> String {
    let runs = numbers.chunk_by(|number, next| number + 1 == *next);
    let runs = runs.map(|run| match run {
        [number] => number.to_string(),
        _ => format!("{}-{}", run[0], run[run.len() - 1]),
    });
    runs.collect::<Vec<_>>().join(", ")
}

/// Returns whether a text of [`ranges`] has a number.
fn has_number(ranges: &str, number: u8) -> bool {
    ranges.split(", ").any(|run| {
        let (first, last) = run.split_once('-').unwrap_or((run, run));
        (first.parse().unwrap()..=last.parse().unwrap()).contains(&number)
    })
}

/// Returns the facts about a module. `recorded` says which parameters the module had at
/// first. A save stores every value, so only a parameter that joined later takes its
/// default when an older project loads.
fn describe(place: &str, module: &ModuleDescriptor, recorded: &str) -> Vec<String> {
    let name = format!("{place}, module {}", module.kind().number());
    let title = format!("{name}: first parameters ");
    let mut present: Vec<_> = module.parameters().iter().map(Descriptor::number).collect();
    present.sort_unstable();
    let first = recorded.lines().find_map(|line| line.strip_prefix(&title));
    let first = first.map_or_else(|| ranges(&present), str::to_owned);
    let mut lines = vec![name.clone(), format!("{title}{first}")];
    for parameter in module.parameters() {
        let name = format!(
            "{name}, parameter {} {}",
            parameter.number(),
            parameter.name()
        );
        let scope = parameter.scope();
        if let Curve::Choices(entries) = parameter.curve() {
            lines.push(format!("{name}: {scope:?} Choices"));
            let entries = entries.iter().enumerate();
            lines.extend(entries.map(|(index, entry)| format!("{name}: entry {index} {entry}")));
        } else {
            lines.push(format!("{name}: {scope:?} {:?}", parameter.curve()));
        }
        if !has_number(&first, parameter.number()) {
            let default = parameter.default_value();
            let default = match parameter.curve() {
                Curve::Choices(entries) => {
                    let count = u8::try_from(entries.len()).unwrap();
                    format!("entry {}", default.choice(count))
                }
                _ => format!("{default:?}"),
            };
            lines.push(format!("{name}: {default} by default"));
        }
        if let Some(value) = parameter.note_value() {
            lines.push(format!("{name}: adds the {value:?} of a note"));
        }
        if place.starts_with(SHARED) {
            continue;
        }
        if parameter.access() != Access::Fixed {
            lines.push(format!("{name}: takes a lane"));
        }
        if parameter.access() == Access::Modulated {
            lines.push(format!("{name}: takes a connection"));
        }
    }
    lines
}

/// Returns the modules other than the instruments, with the names of their places.
fn other_modules() -> Vec<(String, &'static ModuleDescriptor)> {
    let lists = CATALOGUE.lists();
    let slots = ModulatorKind::ALL.map(ModulatorKind::descriptor);
    let mut places = vec![
        ("insert".to_owned(), lists.inserts()),
        ("note effects".to_owned(), lists.note_effects()),
        ("channel".to_owned(), lists.channels()),
        ("slot".to_owned(), &slots),
    ];
    let shared = (0_u8..).zip(lists.shared());
    places.extend(shared.map(|(place, modules)| (format!("{SHARED} {place}"), *modules)));
    let modules = places.iter().flat_map(|(place, modules)| {
        let modules = modules.iter().copied();
        modules.map(|module| (place.clone(), module))
    });
    modules.collect()
}

fn every_module() -> Vec<(String, &'static ModuleDescriptor)> {
    let instruments = CATALOGUE.lists().instruments().iter();
    let instruments = instruments.map(|entry| ("instrument".to_owned(), entry.module()));
    instruments.chain(other_modules()).collect()
}

fn present() -> Vec<String> {
    let instruments = CATALOGUE.lists().instruments().iter();
    let mut lines: Vec<_> = instruments.flat_map(describe_instrument).collect();
    for (place, module) in other_modules() {
        lines.extend(describe(&place, module, RECORDED));
    }
    lines
}

/// Returns the lines of `first` that `second` does not have.
fn missing<'a>(first: &[&'a str], second: &[&str]) -> Vec<&'a str> {
    let lines = first.iter().filter(|line| !second.contains(line));
    lines.copied().collect()
}

fn lines(present: &[String]) -> Vec<&str> {
    present.iter().map(String::as_str).collect()
}

/// A project of an earlier build needs each of these facts. A change gets a new kind or a
/// new parameter number, and the old one stays, or the version of the format rises.
#[test]
fn stored_identifiers_keep_their_meaning() {
    assert_eq!(FORMAT_VERSION, 1, "a new version needs a file of its own");
    let present = present();
    let recorded: Vec<_> = RECORDED.lines().collect();
    let broken = missing(&recorded, &lines(&present));
    assert!(broken.is_empty(), "no longer true: {broken:#?}");
}

/// A new line joins the file in the change that adds the module, parameter, or entry. The
/// failure writes the whole file.
#[test]
fn every_identifier_is_recorded() {
    let present = present();
    let recorded: Vec<_> = RECORDED.lines().collect();
    let added = missing(&lines(&present), &recorded);
    if !added.is_empty() {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("identifiers.txt");
        fs::write(&path, present.join("\n") + "\n").unwrap();
        panic!("{} has new lines: {added:#?}", path.display());
    }
}

/// Returns the parameters whose mark does not say whether they joined their module later.
fn wrong_marks(place: &str, module: &ModuleDescriptor, recorded: &str) -> Vec<String> {
    let name = format!("{place}, module {}", module.kind().number());
    let title = format!("{name}: first parameters ");
    let first = recorded.lines().find_map(|line| line.strip_prefix(&title));
    let is_first = |number| first.is_none_or(|first| has_number(first, number));
    let parameters = module.parameters().iter();
    let wrong = parameters.filter(|entry| entry.is_later() == is_first(entry.number()));
    wrong
        .map(|entry| format!("{name}, parameter {}", entry.number()))
        .collect()
}

#[test]
fn exactly_the_later_parameters_have_the_mark() {
    let wrong = every_module()
        .iter()
        .flat_map(|(place, module)| wrong_marks(place, module, RECORDED))
        .collect::<Vec<_>>();
    assert_eq!(wrong, [""; 0]);
}

#[test]
fn a_wrong_mark_is_found() {
    let [kind, attack, release] = PARAMETERS;
    let first = describe("insert", &module(1, &[kind, attack]), "").join("\n");
    let wrong = |release| wrong_marks("insert", &module(1, &[kind, attack, release]), &first);
    assert_eq!(wrong(release), ["insert, module 1, parameter 2"]);
    assert_eq!(wrong(release.added_later()), [""; 0]);
    let marked = module(1, &[kind, attack.added_later()]);
    let wrong = wrong_marks("insert", &marked, &first);
    assert_eq!(wrong, ["insert, module 1, parameter 1"]);
}

#[test]
fn a_changed_identifier_breaks_a_recorded_line() {
    let [kind, attack, release] = PARAMETERS;
    let square = Curve::Square { max: 9.0 };
    let changed = [
        ("kind", module(2, &PARAMETERS)),
        (
            "number",
            module(1, &[kind, attack, parameter(3, "Release", release.curve())]),
        ),
        (
            "range",
            module(1, &[kind, parameter(1, "Attack", square), release]),
        ),
        ("scope", module(1, &[kind, attack.per_voice(), release])),
        (
            "value of a note",
            module(
                1,
                &[kind, attack.with_note_value(NoteValue::Level), release],
            ),
        ),
        (
            "access",
            module(
                1,
                &[kind, attack.with_access(Access::AutomatedOnly), release],
            ),
        ),
        ("removal", module(1, &[kind, attack])),
        (
            "exchange",
            module(
                1,
                &[
                    kind,
                    parameter(1, "Release", release.curve()),
                    parameter(2, "Attack", attack.curve()),
                ],
            ),
        ),
        (
            "order of a list",
            module(
                1,
                &[
                    parameter(0, "Type", Curve::Choices(&["High", "Low"])),
                    attack,
                    release,
                ],
            ),
        ),
        (
            "end of a list",
            module(
                1,
                &[
                    parameter(0, "Type", Curve::Choices(&["Low"])),
                    attack,
                    release,
                ],
            ),
        ),
    ];
    let recorded = describe("insert", &MODULE, "");
    for (change, module) in &changed {
        let present = describe("insert", module, "");
        assert!(
            !missing(&lines(&recorded), &lines(&present)).is_empty(),
            "{change}"
        );
    }
    let recorded = describe_instrument(&Instrument::new(&MODULE, 2).with_chops());
    for instrument in [
        Instrument::new(&MODULE, 1).with_chops(),
        Instrument::new(&MODULE, 2),
    ] {
        let present = describe_instrument(&instrument);
        assert!(
            !missing(&lines(&recorded), &lines(&present)).is_empty(),
            "{instrument:?}"
        );
    }
}

#[test]
fn an_addition_only_adds_lines() {
    let [_, attack, release] = PARAMETERS;
    let longer = parameter(0, "Type", Curve::Choices(&["Low", "High", "Band"]));
    let decay = parameter(3, "Decay", Curve::Square { max: 8.0 });
    let recorded = describe("insert", &MODULE, "");
    let present = module(1, &[longer, attack, release, decay]);
    let present = describe("insert", &present, &recorded.join("\n"));
    assert_eq!(missing(&lines(&recorded), &lines(&present)), [""; 0]);
    assert_eq!(
        missing(&lines(&present), &lines(&recorded)),
        [
            "insert, module 1, parameter 0 Type: entry 2 Band",
            "insert, module 1, parameter 0 Type: takes a connection",
            "insert, module 1, parameter 3 Decay: Track Square { max: 8.0 }",
            "insert, module 1, parameter 3 Decay: Norm(0) by default",
            "insert, module 1, parameter 3 Decay: takes a lane",
            "insert, module 1, parameter 3 Decay: takes a connection",
        ]
    );
}

#[test]
fn a_later_list_can_grow_without_a_change_of_its_default() {
    let [kind, attack, _] = PARAMETERS;
    let first = describe("insert", &module(1, &[kind, attack]), "").join("\n");
    let with_list = |names: &'static [&'static str], default| {
        let count = u8::try_from(names.len()).unwrap();
        let default = Norm::for_choice(default, count);
        let shape = Descriptor::new(2, "Shape", Unit::None, Curve::Choices(names), default);
        describe("insert", &module(1, &[kind, attack, shape]), &first)
    };
    let recorded = with_list(&["Sine", "Saw"], 1);
    let longer = with_list(&["Sine", "Saw", "Square"], 1);
    assert_eq!(missing(&lines(&recorded), &lines(&longer)), [""; 0]);
    let other = with_list(&["Sine", "Saw"], 0);
    assert_eq!(
        missing(&lines(&recorded), &lines(&other)),
        ["insert, module 1, parameter 2 Shape: entry 1 by default"]
    );
}

#[test]
fn only_the_default_of_a_later_parameter_is_a_fact() {
    let [kind, attack, release] = PARAMETERS;
    let with_default = |parameter: Descriptor, default| {
        let (number, name) = (parameter.number(), parameter.name());
        Descriptor::new(number, name, Unit::None, parameter.curve(), default)
    };
    let decay = parameter(3, "Decay", release.curve());
    let first = describe("insert", &MODULE, "").join("\n");
    let recorded = module(1, &[kind, attack, release, decay]);
    let recorded = describe("insert", &recorded, &first);
    let changed = with_default(decay, Norm::ONE);
    let changed = module(1, &[kind, attack, release, changed]);
    let changed = describe("insert", &changed, &recorded.join("\n"));
    assert_eq!(
        missing(&lines(&recorded), &lines(&changed)),
        ["insert, module 1, parameter 3 Decay: Norm(0) by default"]
    );

    let release = with_default(release, Norm::ONE);
    let present = describe("insert", &module(1, &[kind, attack, release]), &first);
    assert_eq!(present.join("\n"), first);
}

#[test]
fn a_parameter_that_fills_a_gap_has_its_default_as_a_fact() {
    let [kind, attack, release] = PARAMETERS;
    let decay = parameter(7, "Decay", release.curve());
    let recorded = describe("insert", &module(1, &[kind, attack, decay]), "");
    assert_eq!(recorded[1], "insert, module 1: first parameters 0-1, 7");
    let present = module(1, &[kind, attack, release, decay]);
    let present = describe("insert", &present, &recorded.join("\n"));
    let added = missing(&lines(&present), &lines(&recorded));
    assert!(added.contains(&"insert, module 1, parameter 2 Release: Norm(0) by default"));
    assert_eq!(missing(&lines(&recorded), &lines(&present)), [""; 0]);
}
