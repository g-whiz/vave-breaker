//! Times instructions and kernels in the RAM of an FM-1 in download mode.
//!
//! The ROM calls the program once, which installs its handler of commands and
//! returns. Each later command runs one case for well below a second and answers
//! with its median. Nothing runs in between, and nothing here writes flash.
//!
//! On the host the program only compiles, and it does nothing there.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

#[cfg(target_os = "none")]
mod assembly;
mod calibration;
mod clock;
mod partial;
mod registers;
mod sampler;

use core::cell::UnsafeCell;

use partial::Progress;
use sampler::Sampler;
use vave_dsp as _;
use vave_kernels::{
    BLOCK_FRAMES, BlockKernel, Digest, EngineMemory, Event, Kernel, LINE_SAMPLES,
    load::{DELAY_SAMPLES, FullLoad, Stage},
    record::Input,
    timing::Signal,
};
use vave_ram_timing::{
    CASE_WORDS, CASES, Case, DrumHit, FIRST_COMMAND, HEADER_WORDS, Measurement, READ_RAM,
    RESULT_WORDS, RESULTS_START, STAGE_WORDS, Work,
};

#[cfg(not(target_os = "none"))]
fn main() {}

/// The blocks before the first timed one, after which no parameter moves.
const LEAD_BLOCKS: usize = 8;
const TIMED_BLOCKS: usize = 24;
const _: () = assert!(TIMED_BLOCKS <= vave_ram_timing::MOST_SAMPLES);

const BLOCK_BYTES: usize = 31;
const ANSWER_BYTES: u32 = 16;

/// Data that only the handler uses.
struct Exclusive<T>(UnsafeCell<T>);

#[expect(
    unsafe_code,
    reason = "a static needs this promise, and the program has one handler"
)]
// SAFETY: Only `ram_timing_handle` reaches the contents. The ROM calls it for one
// command at a time and on one core.
unsafe impl<T> Sync for Exclusive<T> {}

#[cfg_attr(
    target_os = "none",
    expect(
        unsafe_code,
        reason = "the computer reads the results at a fixed address"
    )
)]
#[cfg_attr(target_os = "none", unsafe(link_section = ".results"))]
static RESULTS: Exclusive<[u32; RESULT_WORDS]> = Exclusive(UnsafeCell::new([0; RESULT_WORDS]));

static LOAD: Exclusive<FullLoad> = Exclusive(UnsafeCell::new(FullLoad::new()));

static LINE: Exclusive<[i16; LINE_SAMPLES]> = Exclusive(UnsafeCell::new([0; LINE_SAMPLES]));

static DELAY: Exclusive<[i16; DELAY_SAMPLES]> = Exclusive(UnsafeCell::new([0; DELAY_SAMPLES]));

static PROGRESS: Exclusive<Progress> = Exclusive(UnsafeCell::new(Progress::new()));

/// Handles one command, and says in `reply` which bytes answer it: their address
/// and their number.
///
/// Returns 1 for a command of this program, and 0 for any other, which the ROM
/// then handles.
///
/// # Safety
///
/// `block` points to the 31 bytes of a USB command block, `answer` to 16 bytes and
/// `reply` to two words that nothing else uses during the call, and no other call
/// is running.
#[expect(
    unsafe_code,
    reason = "the ROM passes addresses, and the entry code finds the function by its name"
)]
#[unsafe(no_mangle)]
unsafe extern "C" fn ram_timing_handle(
    block: *const [u8; BLOCK_BYTES],
    answer: *mut [u8; ANSWER_BYTES as usize],
    reply: *mut [u32; 2],
) -> u32 {
    // SAFETY: The caller passes readable bytes, which need no alignment.
    let block = unsafe { block.read() };
    // SAFETY: The caller passes two aligned words that nothing else uses.
    let reply = unsafe { &mut *reply };
    *reply = [0; 2];

    let [
        _,
        _,
        _,
        _,
        _,
        _,
        _,
        _,
        w0,
        w1,
        w2,
        w3,
        _,
        _,
        _,
        c0,
        c1,
        a0,
        a1,
        a2,
        a3,
        l0,
        l1,
        ..,
    ] = block;
    let wanted = u32::from_le_bytes([w0, w1, w2, w3]);
    let command = u16::from_be_bytes([c0, c1]);
    if command == READ_RAM {
        let start = u32::from_be_bytes([a0, a1, a2, a3]);
        let length = u32::from(u16::from_be_bytes([l0, l1]));
        let is_allowed = start
            .checked_sub(RESULTS_START)
            .and_then(|offset| offset.checked_add(length))
            .is_some_and(|end| end as usize <= 4 * RESULT_WORDS);
        if !is_allowed || length == 0 {
            return 0;
        }
        *reply = [start, length];
        return 1;
    }
    let Some(index) = command.checked_sub(FIRST_COMMAND).map(usize::from) else {
        return 0;
    };
    let Some(case) = CASES.get(index) else {
        return 0;
    };

    // SAFETY: No other call runs, so nothing else uses the load.
    let load = unsafe { &mut *LOAD.0.get() };
    // SAFETY: As above.
    let line = unsafe { &mut *LINE.0.get() };
    // SAFETY: As above.
    let delay = unsafe { &mut *DELAY.0.get() };
    let memory = &mut EngineMemory::new(load, line, delay);
    // SAFETY: As above.
    let progress = unsafe { &mut *PROGRESS.0.get() };
    let clock = clock::Clock::start();
    let header = clock.header();
    let (measurement, stages) = if let Work::Load(load) = case.work {
        let (measurement, stages) = progress.step((index, load, case.commands()), &clock, memory);
        (measurement, Some(stages))
    } else {
        progress.forget();
        (measure(index, case, &clock, memory), None)
    };
    clock.stop();
    // SAFETY: As above. The ROM sends the results only after this call.
    let results = unsafe { &mut *RESULTS.0.get() };
    let (start, others) = results.split_at_mut(HEADER_WORDS);
    let (cases, loads) = others.split_at_mut(CASES.len() * CASE_WORDS);
    if start[0] == 0 {
        start.copy_from_slice(&header.words());
    }
    if let Some(place) = cases.as_chunks_mut::<CASE_WORDS>().0.get_mut(index) {
        *place = measurement.words();
    }
    let place = Case::number_among_loads(index);
    if let Some(stages) = stages
        && let Some(place) = loads.as_chunks_mut::<STAGE_WORDS>().0.get_mut(place)
    {
        *place = stages.words();
    }

    let mut bytes = [0; ANSWER_BYTES as usize];
    bytes[..2].copy_from_slice(&command.to_be_bytes());
    let fields = [
        measurement.samples,
        measurement.cycles.median,
        measurement.ticks.median,
    ];
    for (place, field) in bytes[4..].as_chunks_mut::<4>().0.iter_mut().zip(fields) {
        *place = field.to_be_bytes();
    }
    // SAFETY: The caller passes 16 bytes that nothing else uses, and bytes need no
    // alignment.
    unsafe { answer.write(bytes) };
    *reply = [address(answer), wanted.min(ANSWER_BYTES)];
    1
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "an address of the device has 32 bits, and the host does not run this"
)]
fn address(answer: *mut [u8; ANSWER_BYTES as usize]) -> u32 {
    answer.expose_provenance() as u32
}

fn measure(
    index: usize,
    case: &Case,
    clock: &clock::Clock,
    memory: &mut EngineMemory<'_>,
) -> Measurement {
    let mut sampler = Sampler::new(clock.is_timer_free());
    let mut digest = Digest::new();
    match case.work {
        Work::Calibration => {
            if let Some(function) = calibration::FUNCTIONS.get(index) {
                for _ in 0..TIMED_BLOCKS {
                    sampler.time(|| {
                        function();
                    });
                }
            }
        }
        Work::Block => {
            if let Some(Some(kernel)) = KERNELS.get(index) {
                kernel.run(memory.empty_line(), &mut |process| {
                    time_blocks(&mut sampler, &mut digest, &mut |left, right| {
                        process(left, right);
                    });
                });
            }
        }
        Work::DrumHit => {
            if let Ok(mut hit) = DrumHit::new() {
                time_blocks(&mut sampler, &mut digest, &mut |left, _| hit.render(left));
            }
        }
        Work::Load(_) => {}
        Work::Ticks => {
            const { ticks_kernel() }.trace_engine(memory, &mut |event| match event {
                Event::BlockStart => sampler.start(),
                Event::StageEnd(Stage::Modulation) => sampler.stop(),
                Event::StageEnd(_) | Event::CallEnd(_) => {}
                Event::Result(word) => digest.add(word),
            });
        }
    }
    let mut measurement = sampler.finish();
    measurement.digest = digest.value();
    measurement
}

/// The kernel of each case with blocks, chosen by the compiler, so that the program
/// holds no code of the other kernels.
static KERNELS: [Option<BlockKernel>; CASES.len()] = {
    let mut kernels = [None; CASES.len()];
    let mut index = 0;
    while index < kernels.len() {
        if matches!(CASES[index].work, Work::Block) {
            kernels[index] = match find(CASES[index].name) {
                Some(kernel) => kernel.blocks(),
                None => None,
            };
            assert!(kernels[index].is_some(), "a case names no kernel of blocks");
        }
        index += 1;
    }
    kernels
};

/// Returns the kernel of the one case with control ticks. As a constant, it leaves the
/// program without the code for other kinds of kernels.
const fn ticks_kernel() -> Kernel {
    let mut kernel = None;
    let mut index = 0;
    while index < CASES.len() {
        if matches!(CASES[index].work, Work::Ticks) {
            assert!(kernel.is_none(), "two cases have control ticks");
            kernel = find(CASES[index].name);
        }
        index += 1;
    }
    assert!(kernel.is_some(), "a case names no kernel");
    match kernel {
        Some(kernel) => kernel,
        None => Kernel::ALL[0],
    }
}

const fn find(name: &str) -> Option<Kernel> {
    let mut kernels: &[Kernel] = &Kernel::ALL;
    while let [kernel, others @ ..] = kernels {
        if is_same(kernel.name().as_bytes(), name.as_bytes()) {
            return Some(*kernel);
        }
        kernels = others;
    }
    None
}

const fn is_same(mut left: &[u8], mut right: &[u8]) -> bool {
    while let ([a, left_rest @ ..], [b, right_rest @ ..]) = (left, right) {
        if *a != *b {
            return false;
        }
        (left, right) = (left_rest, right_rest);
    }
    left.is_empty() && right.is_empty()
}

type Block = [f32; BLOCK_FRAMES];

fn time_blocks(
    sampler: &mut Sampler,
    digest: &mut Digest,
    process: &mut dyn FnMut(&mut Block, &mut Block),
) {
    let mut signal = Signal::new(Input::FullScale);
    let (mut left, mut right) = ([0.0; BLOCK_FRAMES], [0.0; BLOCK_FRAMES]);
    for block in 0..LEAD_BLOCKS + TIMED_BLOCKS {
        signal.fill(&mut left, &mut right);
        if block < LEAD_BLOCKS {
            process(&mut left, &mut right);
        } else {
            sampler.time(|| process(&mut left, &mut right));
        }
        for sample in left.iter().chain(&right) {
            digest.add(sample.to_bits());
        }
    }
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
