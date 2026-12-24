//! Chooses the linker scripts of each device image when it is built for the
//! device.

/// The end of the application area in the flash window. The linker script of `fm1`
/// leaves the last third of this area out by default, and the image with the
/// results of all kernels needs it. The firmware keeps the smaller limit.
const APPLICATION_END: u32 = 0x020D_8000;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("none") {
        return;
    }
    let directory = env!("CARGO_MANIFEST_DIR");
    println!("cargo::rerun-if-changed=stacks.ld");
    println!("cargo::rustc-link-arg-bins=-Tfm1.ld");
    println!("cargo::rustc-link-arg-bins=-T{directory}/stacks.ld");
    println!(
        "cargo::rustc-link-arg-bin=vave-dsp-check=--defsym=__fm1_assets_xip_end={APPLICATION_END:#x}"
    );
    for script in ["../vave-recovery-core/layout.ld", "image.ld"] {
        println!("cargo::rerun-if-changed={script}");
        println!("cargo::rustc-link-arg-bin=vave-firmware=-T{directory}/{script}");
    }
}
