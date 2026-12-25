//! The emulated FM-1.

use core::ops::Range;

use fm1_core::{Bus as _, Cpu};
use fm1_soc::{
    Soc,
    machine::{Machine, Options, cpu0_between},
};

use crate::{
    bus::{BoardBus, State},
    cost::Meter,
    cpu1::{Cpu1, Program},
    machine::{ENTRY_OFFSET, FLASH_WINDOW},
};

const ERASED: u8 = 0xff;
/// How far the first processor may run ahead of the second one.
const INSTRUCTIONS_PER_TURN: u32 = 128;
/// The stack of the code that runs outside interrupts.
const MAIN_STACK: Stack = Stack {
    name: "main stack",
    place: 0x01c7_8000..0x01c7_c000,
};
/// The stack of the interrupts, which an image names in the register `ssp`.
const INTERRUPT_STACK: Stack = Stack {
    name: "stack of the interrupts",
    place: 0x01c7_7000..0x01c7_8000,
};
/// The part of each stack that an image must leave unused.
const STACK_RESERVE: u32 = 0x400;
/// What fills both stacks before an image starts.
const UNUSED: u32 = 0xa5a5_a5a5;

/// The place that an image must give to one of its two stacks.
struct Stack {
    name: &'static str,
    place: Range<u32>,
}

impl Stack {
    const fn reserve(&self) -> Range<u32> {
        self.place.start..self.place.start + STACK_RESERVE
    }

    fn overflow(&self) -> String {
        let Self { name, .. } = self;
        format!("the {name} has fewer than {STACK_RESERVE} bytes left")
    }

    fn check_pointer(&self, pointer: u32) -> Result<(), String> {
        let Self { name, place } = self;
        if pointer > place.end {
            Err(format!(
                "the stack pointer {pointer:#010x} lies above the {name}"
            ))
        } else if pointer < self.reserve().end {
            Err(self.overflow())
        } else {
            Ok(())
        }
    }
}

/// The two stack pointers that an image finds.
#[derive(Clone, Copy, Debug)]
struct StackPointers {
    main: u32,
    interrupts: u32,
}

impl StackPointers {
    const fn of(cpu: &Cpu) -> Self {
        Self {
            main: cpu.sp,
            interrupts: cpu.ssp,
        }
    }

    /// Returns whether the image has named the stack of its interrupts, which it does
    /// before it names the main stack.
    ///
    /// # Errors
    ///
    /// Returns a description of a place that is neither the one that the image found
    /// nor the one that the checks know.
    fn are_replaced(self, cpu: &Cpu) -> Result<bool, String> {
        let end = INTERRUPT_STACK.place.end;
        if cpu.ssp == end {
            Ok(true)
        } else if cpu.ssp == self.interrupts {
            Ok(false)
        } else {
            Err(format!(
                "the {} starts at {:#010x}, and the checks know only one that starts at {end:#010x}",
                INTERRUPT_STACK.name, cpu.ssp
            ))
        }
    }

    /// Checks the stack pointer that is in use.
    fn check(self, cpu: &Cpu) -> Result<(), String> {
        if !self.are_replaced(cpu)? || cpu.user && cpu.sp == self.main {
            return Ok(());
        }
        let stack = if cpu.user {
            MAIN_STACK
        } else {
            INTERRUPT_STACK
        };
        stack.check_pointer(cpu.sp)
    }
}

/// Why [`Board::run`] returned.
#[derive(Clone, Debug)]
pub(crate) enum Stop {
    /// The instructions are used up.
    Budget,
    /// The image has asked for a reset of the cores. The board carries no such reset out.
    CoreReset {
        /// What the ROM would find.
        state: State,
        /// Whether an interrupt could still have come before the reset.
        interrupts_enabled: bool,
    },
    /// The chip is about to reset. [`Board::reset`] carries the reset out.
    ResetDue,
}

/// An emulated FM-1 with one device image.
pub(crate) struct Board {
    cpu: Cpu,
    cpu1: Option<Cpu1>,
    bus: BoardBus,
    ticked: bool,
    steps_singly: bool,
    found: StackPointers,
    flash: Vec<u8>,
}

impl Board {
    /// Creates a board that has just been switched on, with `image` in its flash
    /// window and a processor clock of `mhz`.
    pub(crate) fn power_on(image: &[u8], mhz: u32) -> Self {
        let mut window = vec![ERASED; usize::from(ENTRY_OFFSET)];
        window.extend_from_slice(image);
        let options = Options {
            jit: true,
            mhz: mhz.into(),
            ..Options::default()
        };
        let entry = FLASH_WINDOW + u32::from(ENTRY_OFFSET);
        let Machine { cpu, mut soc, .. } = Machine::from_image(window, entry, &options);
        soc.take_boot(&cpu);
        for address in (INTERRUPT_STACK.place.start..MAIN_STACK.place.end).step_by(4) {
            soc.write32(address, UNUSED);
        }
        Self {
            found: StackPointers::of(&cpu),
            cpu,
            cpu1: None,
            flash: soc.flash.mem.clone(),
            bus: BoardBus::new(soc),
            ticked: false,
            steps_singly: false,
        }
    }

    pub(crate) const fn soc(&self) -> &Soc {
        &self.bus.soc
    }

    pub(crate) const fn bus(&mut self) -> &mut BoardBus {
        &mut self.bus
    }

    /// Starts the second processor, as an image would.
    pub(crate) fn start_cpu1(&mut self, program: Program) {
        self.cpu1 = Some(self.bus.start_cpu1(program));
    }

    /// Returns whether the image has erased or programmed flash.
    pub(crate) fn flash_has_changed(&self) -> bool {
        self.soc().flash.revision != 0 || self.soc().flash.mem != self.flash
    }

    /// Runs `instructions` instructions, or fewer when a reset comes due, and then
    /// checks that the image has left the reserve of both stacks unused.
    ///
    /// # Errors
    ///
    /// Returns a description of what the processor could not do, of the guard
    /// that it tripped, or of the stack that is almost full.
    pub(crate) fn run(&mut self, instructions: u32) -> Result<Stop, String> {
        let stop = self.advance(instructions)?;
        self.check_reserves()?;
        Ok(stop)
    }

    /// Runs like [`run`](Self::run) and checks only the stack pointer, whenever the
    /// processor comes back from compiled code and after each single step.
    fn advance(&mut self, instructions: u32) -> Result<Stop, String> {
        let Self {
            cpu,
            cpu1,
            bus,
            ticked,
            steps_singly,
            found,
            ..
        } = self;
        let mut left = instructions;
        while left > 0 {
            if core::mem::take(ticked) || bus.soc.tick() {
                bus.advance();
            }
            if bus.soc.reset_due() {
                return Ok(Stop::ResetDue);
            }
            if bus.clock.processor_is_halted() {
                let passed = bus.soc.tick_room().clamp(1, left.into());
                bus.soc.add_ticks(passed);
                left = left.saturating_sub(u32::try_from(passed).unwrap_or(u32::MAX));
                continue;
            }
            cpu0_between(cpu, &mut bus.soc);
            bus.clock.check_instruction(&mut bus.soc, cpu);
            let fault = |error, pc: u32, bus: &BoardBus| {
                let fault = format!("{error:?} at pc {pc:#010x}");
                match bus.misuse() {
                    Some(misuse) => format!("{misuse}, then {fault}"),
                    None => fault,
                }
            };
            let (mut ran, due) = if *steps_singly || bus.clock.is_switching() {
                (0, false)
            } else {
                let turn = if cpu1.is_some() {
                    left.min(INSTRUCTIONS_PER_TURN)
                } else {
                    left
                };
                cpu.run_fast(bus, turn)
                    .map_err(|error| fault(error, cpu.pc, bus))?
            };
            *ticked = due;
            if ran == 0 {
                cpu.step(bus).map_err(|error| fault(error, cpu.pc, bus))?;
                ran = 1;
            }
            left = left.saturating_sub(ran);
            found.check(cpu)?;
            if let Some(misuse) = bus.misuse() {
                return Err(misuse);
            }
            if let Some(state) = bus.take_core_reset() {
                return Ok(Stop::CoreReset {
                    state,
                    interrupts_enabled: cpu.ie,
                });
            }
            if core::mem::take(&mut cpu.pc_trip) {
                return Err("the processor left the code of the image".to_owned());
            }
            if bus.soc.dbg_cause != 0 {
                return Err(format!("a guard tripped, cause {:#x}", bus.soc.dbg_cause));
            }
            if bus.soc.cpu1_release {
                return Err("the image started the second processor".to_owned());
            }
            if let Some(cpu1) = cpu1 {
                cpu1.run(&mut bus.soc, ran)?;
            }
        }
        Ok(Stop::Budget)
    }

    /// Finds a write to a reserve that no check of the stack pointer has seen.
    fn check_reserves(&mut self) -> Result<(), String> {
        if !self.found.are_replaced(&self.cpu)? {
            return Ok(());
        }
        for stack in [MAIN_STACK, INTERRUPT_STACK] {
            let is_unused = |address| self.bus.soc.read32(address) == UNUSED;
            if !stack.reserve().step_by(4).all(is_unused) {
                return Err(stack.overflow());
            }
        }
        Ok(())
    }

    /// Runs one instruction, checks the stack pointer, and adds the cost of the
    /// instruction to `meter`.
    ///
    /// # Errors
    ///
    /// Returns a description as [`run`](Self::run) does, or for a reset.
    pub(crate) fn step(&mut self, meter: &mut Meter) -> Result<(), String> {
        let address = self.cpu.pc;
        self.steps_singly = true;
        let stop = self.advance(1);
        self.steps_singly = false;
        match stop? {
            Stop::Budget => meter.add(address, self.cpu.pc, || {
                (0..3).fold(0, |window, place| {
                    let half = self.bus.read16(address + 2 * place);
                    window | u64::from(half) << (16 * place)
                })
            }),
            Stop::CoreReset { .. } | Stop::ResetDue => Err("the image reset the chip".to_owned()),
        }
    }

    /// Returns the pointer of the main stack, or `None` during an interrupt, which has a
    /// stack of its own.
    pub(crate) fn main_stack_pointer(&self) -> Option<u32> {
        self.cpu.user.then_some(self.cpu.sp)
    }

    /// Carries out the reset that is due. RAM keeps its contents, and the second
    /// processor is held again.
    pub(crate) fn reset(&mut self) {
        self.bus.soc.chip_reset(&mut self.cpu);
        self.bus.reset();
        self.cpu1 = None;
        self.ticked = false;
    }
}
