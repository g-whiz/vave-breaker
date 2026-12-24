//! One [`Device`] for JavaScript.
//!
//! JavaScript calls [`start`] first and reads the results from the memory of the
//! module. An address stays valid until the next [`start`]. Before it, the functions
//! do nothing and return 0 or the null address.

#![expect(
    unsafe_code,
    reason = "JavaScript finds a function only by a name that the compiler keeps"
)]

use core::ptr;
use std::sync::{Mutex, PoisonError};

use crate::Device;

static DEVICE: Mutex<Option<Device>> = Mutex::new(None);

fn with<Output>(fallback: Output, call: impl FnOnce(&mut Device) -> Output) -> Output {
    let mut device = DEVICE.lock().unwrap_or_else(PoisonError::into_inner);
    device.as_mut().map_or(fallback, call)
}

/// Creates the device, in place of an earlier one.
#[unsafe(no_mangle)]
pub extern "C" fn start() {
    let mut device = DEVICE.lock().unwrap_or_else(PoisonError::into_inner);
    *device = Some(Device::new());
}

/// Calls [`Device::press`].
#[unsafe(no_mangle)]
pub extern "C" fn press(control: u8) {
    with((), |device| device.press(control));
}

/// Calls [`Device::release`].
#[unsafe(no_mangle)]
pub extern "C" fn release(control: u8) {
    with((), |device| device.release(control));
}

/// Calls [`Device::turn`].
#[unsafe(no_mangle)]
pub extern "C" fn turn(knob: u8, detents: i8) {
    with((), |device| device.turn(knob, detents));
}

/// Calls [`Device::set_volume`].
#[unsafe(no_mangle)]
pub extern "C" fn set_volume(volume: f32) {
    with((), |device| device.set_volume(volume));
}

/// Calls [`Device::render`], and returns the address of the samples of the left
/// channel, which those of the right channel follow.
#[unsafe(no_mangle)]
pub extern "C" fn render() -> *const f32 {
    with(ptr::null(), |device| {
        device.render().as_flattened().as_ptr()
    })
}

/// Returns the address of [`Device::pixels`].
#[unsafe(no_mangle)]
pub extern "C" fn pixels() -> *const u8 {
    with(ptr::null(), |device| device.pixels().as_ptr())
}

/// Calls [`Device::pictures`].
#[unsafe(no_mangle)]
pub extern "C" fn pictures() -> u32 {
    with(0, |device| device.pictures())
}

/// Returns one of the words of [`Device::lights`].
#[unsafe(no_mangle)]
pub extern "C" fn lights(word: usize) -> u32 {
    with(0, |device| {
        device.lights().get(word).copied().unwrap_or_default()
    })
}
