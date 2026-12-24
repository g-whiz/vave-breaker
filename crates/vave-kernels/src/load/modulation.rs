use core::hint::black_box;

use vave_mod::{ModulatorKind, Place, Scope, VoiceIndex};

use super::{
    Cores, FullLoad, Lines, LoadKernel, Stage, StagedProcess, TICK_FRAMES,
    patch::{self, Filling, Slots, TICK_ADVANCE, Wires},
};
use crate::{BLOCK_FRAMES, Kernel};

const TICKS: usize = BLOCK_FRAMES / TICK_FRAMES;

/// The voices on each track of the full load.
const LOAD: &[usize] = &[1, 4, 4, 4];

/// What happens before the first tick of each block.
#[derive(Clone, Copy, Debug)]
enum Event {
    Nothing,
    /// A connection changes on every track.
    PatchChange,
    /// Another clip starts on every track.
    Scene,
    /// Every track loads a whole patch, and its notes start again.
    Load,
}

/// Declares one kernel for each setting. A kernel is a plain function, so that a
/// caller can time each block of it.
macro_rules! kernels {
    ($($name:literal: $voices:expr, $slots:expr, $wires:expr, $lanes:expr, $event:expr, $known:expr;)+) => {
        pub(crate) const KERNELS: &[Kernel] = &[$(
            Kernel::from_load($name, LoadKernel::new(|load, _: Lines<'_>, drive| {
                const FILLING: Filling = Filling {
                    slots: $slots,
                    wires: $wires,
                    has_lanes: $lanes,
                };
                run(load, $voices, FILLING, $event, drive);
            }, Cores::Either), $known),
        )+];
    };
}

const fn track(kind: ModulatorKind) -> Slots {
    Slots::Same(kind, Scope::Track, 4)
}

const fn voice(kind: ModulatorKind) -> Slots {
    Slots::Same(kind, Scope::Voice, 4)
}

const ONE_LFO: Slots = Slots::Same(ModulatorKind::Lfo, Scope::Track, 1);
const ONE_VOICE_LFO: Slots = Slots::Same(ModulatorKind::Lfo, Scope::Voice, 1);

kernels! {
    "mod-empty": &[0], Slots::Empty, Wires::Empty, false, Event::Nothing, (24, 0x456f_3723_9bcc_d9d5);
    "mod-voices": &[4], Slots::Empty, Wires::Empty, false, Event::Nothing, (24, 0x003d_61dd_91ea_1b45);
    "mod-lfo-track": &[0], track(ModulatorKind::Lfo), Wires::Empty, false, Event::Nothing, (24, 0x456f_3723_9bcc_d9d5);
    "mod-lfo-common": &[0], voice(ModulatorKind::Lfo), Wires::Empty, false, Event::Nothing, (24, 0x456f_3723_9bcc_d9d5);
    "mod-lfo-voices": &[4], voice(ModulatorKind::Lfo), Wires::Empty, false, Event::Nothing, (24, 0x003d_61dd_91ea_1b45);
    "mod-envelope-track": &[0], track(ModulatorKind::Envelope), Wires::Empty, false, Event::Nothing, (24, 0x456f_3723_9bcc_d9d5);
    "mod-envelope-common": &[0], voice(ModulatorKind::Envelope), Wires::Empty, false, Event::Nothing, (24, 0x456f_3723_9bcc_d9d5);
    "mod-envelope-voices": &[4], voice(ModulatorKind::Envelope), Wires::Empty, false, Event::Nothing, (24, 0x003d_61dd_91ea_1b45);
    "mod-steps-track": &[0], track(ModulatorKind::Steps), Wires::Empty, false, Event::Nothing, (24, 0x456f_3723_9bcc_d9d5);
    "mod-steps-common": &[0], voice(ModulatorKind::Steps), Wires::Empty, false, Event::Nothing, (24, 0x456f_3723_9bcc_d9d5);
    "mod-steps-voices": &[4], voice(ModulatorKind::Steps), Wires::Empty, false, Event::Nothing, (24, 0x003d_61dd_91ea_1b45);
    "mod-random-track": &[0], track(ModulatorKind::Random), Wires::Empty, false, Event::Nothing, (24, 0x456f_3723_9bcc_d9d5);
    "mod-random-common": &[0], voice(ModulatorKind::Random), Wires::Empty, false, Event::Nothing, (24, 0x456f_3723_9bcc_d9d5);
    "mod-random-voices": &[4], voice(ModulatorKind::Random), Wires::Empty, false, Event::Nothing, (24, 0x003d_61dd_91ea_1b45);
    "mod-track-1-connection": &[0], ONE_LFO, Wires::Same(1, 1, 0), false, Event::Nothing, (24, 0x8fdb_e057_a28f_ac48);
    "mod-track-13-connections": &[0], ONE_LFO, Wires::Same(13, 1, 0), false, Event::Nothing, (24, 0x9962_ea01_aff6_88d0);
    "mod-track-13-linear": &[0], ONE_LFO, Wires::Same(13, 1, 4), false, Event::Nothing, (24, 0xdd37_6dc4_8e3d_fb9b);
    "mod-track-13-exponential": &[0], ONE_LFO, Wires::Same(13, 0, 4), false, Event::Nothing, (24, 0xdb03_236e_ceea_60de);
    "mod-voice-1-connection": &[4], ONE_VOICE_LFO, Wires::Same(1, 65, 0), false, Event::Nothing, (24, 0xd488_721d_36a3_1003);
    "mod-voice-13-connections": &[4], ONE_VOICE_LFO, Wires::Same(13, 65, 0), false, Event::Nothing, (24, 0x77a9_67ab_da3b_8cc6);
    "mod-voice-13-linear": &[4], ONE_VOICE_LFO, Wires::Same(13, 65, 4), false, Event::Nothing, (24, 0x0501_1ba3_fd08_bddd);
    "mod-voice-13-exponential": &[4], ONE_VOICE_LFO, Wires::Same(13, 64, 4), false, Event::Nothing, (24, 0x4f34_1f74_a05a_3a21);
    "mod-lanes": &[0], Slots::Empty, Wires::Empty, true, Event::Nothing, (24, 0xe9a1_43fe_e612_1bae);
    "mod-full-0": &[0], Slots::Full, Wires::Full, true, Event::Nothing, (24, 0xd298_f163_5e16_9cfc);
    "mod-full-4": &[4], Slots::Full, Wires::Full, true, Event::Nothing, (24, 0x689f_cbac_4212_e5da);
    "mod-two-tracks": &[4, 4], Slots::Full, Wires::Full, true, Event::Nothing, (24, 0x5b84_f53b_ee72_7481);
    "mod-change": &[4], Slots::Full, Wires::Full, true, Event::PatchChange, (24, 0x689f_cbac_4212_e5da);
    "mod-patch": &[4], Slots::Full, Wires::Full, true, Event::Load, (24, 0xd85f_f0fe_badc_8925);
    "mod-load": LOAD, Slots::Full, Wires::Full, true, Event::Nothing, (24, 0xebf0_2ba1_f479_a49d);
    "mod-load-scene": LOAD, Slots::Full, Wires::Full, true, Event::Scene, (24, 0xa9d9_0a3a_0b9d_4699);
    "mod-dense": &[4; 4], Slots::Full, Wires::Full, true, Event::Nothing, (24, 0x5de1_6809_d838_4192);
    "mod-dense-scene": &[4; 4], Slots::Full, Wires::Full, true, Event::Scene, (24, 0x711b_10d9_58c0_14ad);
}

/// Hands on the modulation of one track for each entry of `voices`. A block writes
/// some values of the first track over its input, so that they reach the results.
fn run(
    load: &mut FullLoad,
    voices: &[usize],
    filling: Filling,
    event: Event,
    drive: &mut dyn FnMut(&mut StagedProcess<'_>),
) {
    for ((track, voices), number) in load.tracks.iter_mut().zip(voices).zip(0..) {
        track.start_modulation(number);
        patch::set_up(&mut track.modulation, filling);
        patch::start_notes(&mut track.modulation, *voices, track.position);
        for _ in 0..TICKS {
            track.position = track.position.advanced(TICK_ADVANCE);
            track.modulation.tick(track.position);
        }
    }
    let mut clip = 0;
    let loaded = load.tracks[0].modulation.patch().clone();
    drive(&mut |left, right, observe| {
        clip += 1;
        let tracks = load.tracks.iter_mut().take(voices.len());
        for (track, voices) in tracks.zip(voices) {
            match event {
                Event::Nothing => {}
                Event::PatchChange => patch::change_patch(&mut track.modulation),
                Event::Load => {
                    track.modulation.load(black_box(&loaded));
                    patch::start_notes(&mut track.modulation, *voices, track.position);
                }
                Event::Scene => patch::start_clip(&mut track.modulation, clip, track.position),
            }
            for _ in 0..TICKS {
                track.position = track.position.advanced(TICK_ADVANCE);
                track.modulation.tick(track.position);
            }
        }
        observe(Stage::Modulation);
        let tracks = load.tracks.iter().take(voices.len());
        for (track, samples) in tracks.zip(left.chunks_mut(32)) {
            for (number, sample) in (0..).zip(samples) {
                let parameter = track
                    .modulation
                    .patch()
                    .parameter(Place::Instrument, number);
                *sample =
                    parameter.map_or(0.0, |parameter| track.modulation.track_value(parameter));
            }
        }
        let modulation = &load.tracks[0].modulation;
        for (sample, number) in right.iter_mut().zip(64..) {
            let parameter = modulation.patch().parameter(Place::Instrument, number);
            *sample = parameter
                .zip(VoiceIndex::all().next())
                .map_or(0.0, |(parameter, voice)| {
                    modulation.voice_value(parameter, voice)
                });
        }
    });
}
