use vave_engine::{Fault, SHOWN_PARAMETERS, TrackReport};

const FAULTS: [Fault; 5] = [
    Fault::DroppedNote,
    Fault::RefusedChange,
    Fault::UnknownModule,
    Fault::SilentRecording,
    Fault::BrokenBlock,
];

#[test]
fn each_fault_has_a_counter_of_its_own() {
    let mut report = TrackReport::new();
    for (times, fault) in (1..).zip(FAULTS) {
        for _ in 0..times {
            report.record(fault);
        }
    }
    assert_eq!(FAULTS.map(|fault| report.count(fault)), [1, 2, 3, 4, 5]);
}

#[test]
fn the_report_holds_as_many_values_as_the_screen_shows() {
    let mut report = TrackReport::new();
    assert_eq!(report.shown(), []);
    report.set_shown((0_u8..20).map(f32::from));
    let expected: Vec<f32> = (0_u8..).map(f32::from).take(SHOWN_PARAMETERS).collect();
    assert_eq!(report.shown(), expected);
    report.set_shown([3.0, 4.0]);
    assert_eq!(report.shown(), [3.0, 4.0]);
}
