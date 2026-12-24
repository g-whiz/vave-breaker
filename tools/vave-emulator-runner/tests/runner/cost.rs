use vave_emulator_runner::{Cost, CostError, Meter, RecordError, largest_stages, measure_cost};
use vave_kernels::load::Stage;

/// Runs the instructions in a row, each with the distance to the one that runs
/// next, and returns their cost.
fn cost(instructions: &[(u64, u32)]) -> Cost {
    let mut meter = Meter::default();
    for (window, next) in instructions {
        let address = u32::try_from(window & 0xffff).unwrap() * 0x100;
        meter
            .add(address, address.wrapping_add(*next), || *window)
            .unwrap();
    }
    meter.take()
}

/// `[r0+0] = r1`
const STORE: (u64, u32) = (0x6081, 2);
/// `r1 = [r0+0]`
const LOAD: (u64, u32) = (0x6001, 2);
/// `r0 = [r0+0]`
const LOAD_ADDRESS: (u64, u32) = (0x6000, 2);
/// `r1 += r1`
const ADD: (u64, u32) = (0x1811, 2);
/// `r5 = r4`
const MOVE: (u64, u32) = (0x1645, 2);
/// `if (--r5 != 0) goto -6`
const LOOP_END: u64 = 0xfffd_ea05;

#[test]
fn instructions_cost_what_the_sources_measured() {
    assert_eq!(cost(&[MOVE; 10]).cycles(), [10, 10]);
    assert_eq!(cost(&[STORE; 10]).cycles(), [15, 21]);
    assert_eq!(cost(&[(LOOP_END, 4); 10]).cycles(), [10, 13]);
    assert_eq!(
        cost(&[(LOOP_END, 0_u32.wrapping_sub(2)); 10]).cycles(),
        [63, 100]
    );
    assert_eq!(cost(&[(LOOP_END, 40); 10]).cycles(), [75, 100]);
}

#[test]
fn the_calibrated_cost_is_what_an_fm1_took() {
    /// `r1 = 0x12345678`
    const LONG_CONSTANT: (u64, u32) = (0x1234_5678_ffc1, 6);
    let calibrated = |instruction| cost(&[instruction; 10]).calibrated_cycles();
    assert_eq!(calibrated(MOVE), 10);
    assert_eq!(calibrated(LONG_CONSTANT), 15);
    assert_eq!(calibrated(STORE), 20);
    assert_eq!(calibrated(LOAD), 20);
    assert_eq!(calibrated((LOOP_END, 4)), 10);
    assert_eq!(calibrated((LOOP_END, 0_u32.wrapping_sub(2))), 60);
    assert_eq!(calibrated((LOOP_END, 6)), 90);
    assert_eq!(cost(&[LOAD, ADD]).calibrated_cycles(), 3);
    assert_eq!(cost(&[LOAD_ADDRESS, LOAD]).calibrated_cycles(), 7);
}

#[test]
fn a_branch_to_itself_ends_a_loop() {
    let loop_of_one = cost(&[(LOOP_END, 0); 10]);
    assert_eq!(loop_of_one.cycles(), [63, 100]);
    assert_eq!(loop_of_one.calibrated_cycles(), 60);
}

#[test]
fn a_paired_float_instruction_costs_what_the_longer_of_both_costs() {
    /// `r4 = r10 * r6 (f)`
    const MULTIPLY: (u64, u32) = (0x46a2_e53f, 4);
    /// `r4 = r10 * r6 (f) #`
    const PAIRED_MULTIPLY: (u64, u32) = (0x46a2_f53f, 4);
    /// `r9 += r1 * r0 (f) #`
    const PAIRED_MULTIPLY_ADD: (u64, u32) = (0x9017_f53f, 4);
    assert_eq!(cost(&[MULTIPLY, LOAD]).cycles(), [3, 4]);
    assert_eq!(cost(&[PAIRED_MULTIPLY, LOAD]).cycles(), [2, 2]);
    assert_eq!(cost(&[PAIRED_MULTIPLY, STORE]).cycles(), [2, 2]);
    assert_eq!(cost(&[PAIRED_MULTIPLY_ADD, LOAD]).cycles(), [4, 4]);
    assert_eq!(cost(&[PAIRED_MULTIPLY, MOVE]).cycles(), [3, 3]);
    let pairs = [PAIRED_MULTIPLY, LOAD, PAIRED_MULTIPLY, STORE];
    assert_eq!(cost(&pairs).cycles(), [4, 4]);
}

#[test]
fn a_run_counts_each_cache_line_of_its_code_once() {
    let mut meter = Meter::default();
    for address in [0x0200_0120, 0x0200_0120, 0x0200_013e, 0x0200_0140] {
        meter.add(address, address + 2, || MOVE.0).unwrap();
    }
    assert_eq!(meter.code_lines(), 2);
    meter.forget_code_lines();
    assert_eq!(meter.code_lines(), 0);
    meter.add(0x0200_017e, 0x0200_0182, || LOOP_END).unwrap();
    assert_eq!(meter.code_lines(), 2);
}

#[test]
fn a_loaded_value_is_ready_one_cycle_after_its_load() {
    assert_eq!(cost(&[LOAD, ADD]).waits(), 1);
    assert_eq!(cost(&[LOAD, MOVE, ADD]).waits(), 0);
    assert_eq!(cost(&[LOAD, MOVE]).waits(), 0);
}

#[test]
fn a_loaded_address_is_ready_three_cycles_after_its_load() {
    assert_eq!(cost(&[LOAD_ADDRESS, LOAD]).waits(), 3);
    assert_eq!(cost(&[LOAD_ADDRESS, MOVE, LOAD]).waits(), 2);
}

#[test]
fn jumps_are_counted_with_the_registers_that_they_save() {
    /// `[--sp] = {r7-r4}`
    const SAVE: (u64, u32) = (0x0467, 2);
    /// `rts`
    const RETURN: (u64, u32) = (0x0080, 40);
    let cost = cost(&[SAVE, RETURN, MOVE]);
    assert_eq!(cost.instructions(), 3);
    assert_eq!(cost.jump_cycles(), 15);
}

#[test]
fn an_unknown_instruction_is_an_error() {
    let error = Meter::default().add(0x0200_0120, 0x0200_0122, || 0xffff_ffff_ffff);
    assert!(error.unwrap_err().contains("0x02000120"));
}

#[test]
fn an_image_without_results_has_no_cost() {
    /// `1: goto 1b`
    const ENDLESS_LOOP: [u8; 2] = [0xf7, 0x9f];
    let error = measure_cost(&ENDLESS_LOOP, 5).unwrap_err();
    assert!(
        matches!(error, CostError::Run(RecordError::Timeout { .. })),
        "{error}"
    );
}

#[test]
fn a_stack_pointer_that_skips_the_reserve_is_found_without_a_write() {
    /// `ssp = 0x01c78000; sp = 0x01c7c000; sp = 0x01c77800; sp = 0x01c7c000; 1: goto 1b`
    const SKIP: [u8; 26] = [
        0xed, 0xff, 0x00, 0x80, 0xc7, 0x01, 0xee, 0xff, 0x00, 0xc0, 0xc7, 0x01, 0xee, 0xff, 0x00,
        0x78, 0xc7, 0x01, 0xee, 0xff, 0x00, 0xc0, 0xc7, 0x01, 0xf7, 0x9f,
    ];
    let error = measure_cost(&SKIP, 5).unwrap_err().to_string();
    assert!(error.contains("the main stack has fewer"), "{error}");
}

#[test]
fn the_largest_cost_of_each_stage_comes_from_any_block() {
    let moves = |count| cost(&vec![MOVE; count]);
    let slowest = [(Stage::Modulation, moves(90)), (Stage::Mix, moves(20))];
    let other = [(Stage::Modulation, moves(10)), (Stage::Mix, moves(30))];
    let one_more = [(Stage::Mix, moves(25)), (Stage::Delay, moves(5))];
    let largest = largest_stages([&slowest[..], &other, &one_more]);
    let expected = [(Stage::Modulation, 90), (Stage::Mix, 30), (Stage::Delay, 5)];
    assert_eq!(largest, expected);
}
