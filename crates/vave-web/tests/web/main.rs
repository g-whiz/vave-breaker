//! Tests of the simulated device through the interface that the page uses.

use vave_web::{Device, FRAMES, PICTURE_BYTES, exports};

const PLAY: u8 = 27 + 12;
const EDIT: u8 = 27 + 6;

fn run(device: &mut Device, millis: usize) -> f32 {
    (0..millis * 441 / 10 / FRAMES).fold(0.0, |peak, _| {
        let samples = device.render().as_flattened().iter();
        samples.fold(peak, |peak: f32, sample| peak.max(sample.abs()))
    })
}

fn tap(device: &mut Device, control: u8) {
    device.press(control);
    run(device, 50);
    device.release(control);
    run(device, 50);
}

fn is_lit(device: &Device, control: u8) -> bool {
    device.lights()[usize::from(control / 32)] >> (control % 32) & 1 == 1
}

#[test]
fn a_new_device_is_silent_and_shows_its_first_picture() {
    let mut device = Device::new();
    assert_eq!(run(&mut device, 500), 0.0);
    assert_eq!(device.pictures(), 1);
    assert_eq!(device.pixels().len(), PICTURE_BYTES);
    let (pixels, _) = device.pixels().as_chunks::<4>();
    assert!(pixels.iter().all(|[.., opacity]| *opacity == u8::MAX));
    assert!(pixels.iter().any(|pixel| *pixel != pixels[0]));
}

#[test]
fn a_clip_key_plays_and_play_stops() {
    let mut device = Device::new();
    tap(&mut device, 0);
    assert!(run(&mut device, 1_000) > 0.05);
    assert!(is_lit(&device, PLAY));
    tap(&mut device, PLAY);
    assert!(!is_lit(&device, PLAY));
}

#[test]
fn a_moving_picture_shows_at_least_twenty_times_a_second() {
    let mut device = Device::new();
    tap(&mut device, 0);
    let before = device.pictures();
    run(&mut device, 2_000);
    let pictures = device.pictures() - before;
    assert!((40..=62).contains(&pictures), "{pictures} pictures");
}

#[test]
fn a_held_key_and_a_turned_knob_change_a_step() {
    let mut device = Device::new();
    device.press(0);
    tap(&mut device, EDIT);
    device.release(0);
    tap(&mut device, PLAY);
    run(&mut device, 500);
    let before = device.pixels().to_vec();
    device.press(0);
    run(&mut device, 200);
    device.turn(3, -10);
    run(&mut device, 200);
    device.release(0);
    run(&mut device, 500);
    assert!(device.pixels() != before);
}

#[test]
fn numbers_without_a_control_do_nothing() {
    let mut device = Device::new();
    run(&mut device, 100);
    let lights = device.lights();
    for number in [41, 64, u8::MAX] {
        device.press(number);
        device.release(number);
        device.turn(number, 1);
    }
    run(&mut device, 100);
    assert_eq!((device.lights(), device.pictures()), (lights, 1));
}

#[test]
fn the_exports_do_nothing_before_the_start() {
    assert!(exports::render().is_null());
    assert!(exports::pixels().is_null());
    exports::press(0);
    exports::start();
    assert!(!exports::render().is_null());
    assert_eq!(exports::lights(2), 0);
}
