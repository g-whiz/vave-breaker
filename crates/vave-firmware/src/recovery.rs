//! The recovery core that the image embeds, its parameters, and the calls into
//! it.

use core::{cell::UnsafeCell, mem::MaybeUninit};

use vave_recovery::{
    ANSWER_BYTES, Path,
    interface::{STATE_BYTES, Table},
};

#[cfg(target_os = "none")]
mod image {
    #![expect(
        unsafe_code,
        reason = "the linker places these items by the names of their sections"
    )]

    use vave_recovery::Parameters;

    const CORE: &[u8] = include_bytes!(env!("RECOVERY_CORE"));

    #[used]
    #[unsafe(link_section = ".recovery_core")]
    static EMBEDDED_CORE: [u8; CORE.len()] = {
        let mut bytes = [0; CORE.len()];
        bytes.copy_from_slice(CORE);
        bytes
    };

    #[used]
    #[unsafe(link_section = ".build_features")]
    static NAMED_FEATURES: [u8; 96] = {
        let features = env!("BUILD_FEATURES").as_bytes();
        let mut bytes = [0; 96];
        let (marker, names) = bytes.split_at_mut(4);
        marker.copy_from_slice(b"VBFL");
        let (names, _) = names.split_at_mut(features.len());
        names.copy_from_slice(features);
        bytes
    };

    #[used]
    #[unsafe(link_section = ".recovery_parameters")]
    static PARAMETERS: Parameters = if cfg!(feature = "recovery-test") {
        Parameters::new(300, 30).with_exchange_before_clearing()
    } else {
        Parameters::new(0, 30)
    };
}

#[repr(C, align(4))]
struct State(UnsafeCell<MaybeUninit<[u8; STATE_BYTES]>>);

#[expect(unsafe_code, reason = "the recovery core shares its state by address")]
// SAFETY: This program only takes the address of the state. The recovery core on
// CPU0 alone uses the contents, in the order that `Core` and `report` keep.
unsafe impl Sync for State {}

static STATE: State = State(UnsafeCell::new(MaybeUninit::uninit()));

#[expect(
    unsafe_code,
    reason = "the linker script gives the address of the core"
)]
#[cfg(target_os = "none")]
fn table() -> &'static Table {
    unsafe extern "C" {
        #[link_name = "__recovery_core"]
        static TABLE: Table;
    }
    // SAFETY: The linker script places the embedded core at this aligned
    // address, and the core starts with its table, which never changes.
    unsafe { &TABLE }
}

#[expect(clippy::panic, reason = "the core is a program for the device only")]
#[cfg(not(target_os = "none"))]
fn table() -> &'static Table {
    panic!("the recovery core runs only on the device");
}

/// Notes that `path` has run.
///
/// It may be called from the main loop and from an interrupt, but not before
/// [`Core::start`].
#[expect(unsafe_code, reason = "the core is a program of its own")]
pub(crate) fn report(path: Path) {
    // SAFETY: The state is filled, because `Core::start` runs before everything
    // else. This call may interrupt any other call, and be interrupted.
    unsafe { (table().progress)(STATE.0.get().cast(), path.number()) };
}

/// The sole right to the calls that must not interrupt each other.
#[derive(Debug)]
pub(crate) struct Core {
    table: &'static Table,
}

impl Core {
    /// Starts the watchdog, counts the start, and reads the key REC. It returns
    /// only when the firmware may go on.
    ///
    /// # Safety
    ///
    /// It is called once, as the first thing that `main` does, while interrupts
    /// are masked.
    #[expect(unsafe_code, reason = "the core is a program of its own")]
    pub(crate) unsafe fn start() -> Self {
        let table = table();
        // SAFETY: The state has the size and the alignment that the interface
        // asks for, and the caller promises that nothing else uses it yet.
        unsafe { (table.start)(STATE.0.get().cast()) };
        Self { table }
    }

    #[expect(unsafe_code, reason = "the core is a program of its own")]
    pub(crate) fn receive(&mut self, byte: u8) {
        // SAFETY: `start` has filled the state, and `self` is borrowed for sole
        // use, so no other call that uses the supervisor is under way.
        unsafe { (self.table.receive)(STATE.0.get().cast(), u32::from(byte)) };
    }

    #[expect(unsafe_code, reason = "the core is a program of its own")]
    pub(crate) fn tick(&mut self) {
        // SAFETY: As for `receive`.
        unsafe { (self.table.tick)(STATE.0.get().cast()) };
    }

    /// Returns the answer that waits to be sent.
    #[expect(unsafe_code, reason = "the core is a program of its own")]
    pub(crate) fn answer(&mut self) -> Option<[u8; ANSWER_BYTES]> {
        let mut answer = [0; ANSWER_BYTES];
        // SAFETY: As for `receive`, and the buffer has the length that the
        // interface asks for.
        let length = unsafe { (self.table.answer)(STATE.0.get().cast(), answer.as_mut_ptr()) };
        (length > 0).then_some(answer)
    }

    #[expect(unsafe_code, reason = "the core is a program of its own")]
    pub(crate) fn answer_sent(&mut self) {
        // SAFETY: As for `receive`.
        unsafe { (self.table.answer_sent)(STATE.0.get().cast()) };
    }
}
