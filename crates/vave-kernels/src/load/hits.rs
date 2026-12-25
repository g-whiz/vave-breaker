use core::{array, hint::black_box};

use vave_dsp::{
    TICK_FRAMES,
    drums::{
        Shift,
        clap::Clap,
        kick::Kick,
        metal::{Loops, Metal, Oscillators},
        presets::{self, Preset, Sound},
        snare::Snare,
    },
};

use super::{BLOCKS_PER_START, Cores, LoadKernel, SetUp, Stage, StagedProcess};
use crate::{BLOCK_FRAMES, Kernel};

/// The kernels that render one drum hit of each model. The first ones play one hit with fixed
/// settings. In those that move, the settings change in each control tick, and a new hit
/// starts in every fourth block, in place of the one before.
pub(crate) const KERNELS: &[Kernel] = &[
    hit(
        "hit-oscillators",
        |_, lines, drive| {
            let Some(memory) = lines.reverb.first_chunk_mut() else {
                return;
            };
            let loops = Loops::new(memory);
            let mut oscillators = Oscillators::new(black_box(1));
            let mut pair = [0.0; TICK];
            render(drive, |output, _| {
                oscillators.render(loops, &mut pair, output);
            });
        },
        (24, 0x128d_1994_3407_c110),
    ),
    hit(
        "hit-kick",
        |_, _, drive| {
            play(&presets::KICK_909, 0.0, drive);
        },
        (24, 0x2921_0e1a_49b3_34bd),
    ),
    hit(
        "hit-snare",
        |_, _, drive| {
            play(&presets::SNARE_909, 0.0, drive);
        },
        (24, 0x3b01_813c_d4fa_960f),
    ),
    hit(
        "hit-hat",
        |_, _, drive| {
            play(&presets::OPEN_HAT_808, 0.0, drive);
        },
        (24, 0x4639_aaaf_5e9a_5367),
    ),
    hit(
        "hit-cymbal",
        |_, _, drive| {
            play(&presets::CYMBAL_808, 0.0, drive);
        },
        (24, 0x0611_d137_3906_5503),
    ),
    hit(
        "hit-clap",
        |_, _, drive| {
            play(&presets::CLAP_808, 0.0, drive);
        },
        (24, 0x9b66_a651_7230_4373),
    ),
    hit(
        "hit-kick-moving",
        |_, _, drive| {
            play(&presets::KICK_909, 1.0, drive);
        },
        (24, 0x20e2_c02c_6e96_a215),
    ),
    hit(
        "hit-snare-moving",
        |_, _, drive| {
            play(&presets::SNARE_909, 1.0, drive);
        },
        (24, 0x5c4a_f4ec_ca69_bb99),
    ),
    hit(
        "hit-hat-moving",
        |_, _, drive| {
            play(&presets::OPEN_HAT_808, 1.0, drive);
        },
        (24, 0x1f92_13e3_9664_5641),
    ),
    hit(
        "hit-cymbal-moving",
        |_, _, drive| {
            play(&presets::CYMBAL_808, 1.0, drive);
        },
        (24, 0xdfea_f5be_1efd_5135),
    ),
    hit(
        "hit-cowbell-moving",
        |_, _, drive| {
            play(&presets::COWBELL_808, 1.0, drive);
        },
        (24, 0xc98a_d4e2_df6e_e97d),
    ),
    hit(
        "hit-clap-moving",
        |_, _, drive| {
            play(&presets::CLAP_808, 1.0, drive);
        },
        (24, 0x521a_733a_81c9_dd8d),
    ),
];

const TICK: usize = TICK_FRAMES as usize;

/// The number of control ticks from one start of all notes to the next.
const TICKS_PER_START: usize = BLOCKS_PER_START as usize * BLOCK_FRAMES / TICK;

const fn hit(name: &'static str, set_up: SetUp, known: (usize, u64)) -> Kernel {
    Kernel::from_load(name, LoadKernel::new(set_up, Cores::Either), known)
}

/// Renders the left channel in control ticks. `tick` gets their number since the last block
/// in which notes start.
fn render(
    drive: &mut dyn FnMut(&mut StagedProcess<'_>),
    mut tick: impl FnMut(&mut [f32; TICK], usize),
) {
    let mut number = 0;
    drive(&mut |left, _, observe| {
        for output in left.as_chunks_mut().0 {
            tick(output, number);
            number = (number + 1) % TICKS_PER_START;
        }
        observe(Stage::Drums);
    });
}

/// Plays a preset whose tone moves by `semitones` and back in turn. If it moves, the hit
/// starts anew together with the notes of the other kernels.
fn play(preset: &Preset, semitones: f32, drive: &mut dyn FnMut(&mut StagedProcess<'_>)) {
    let tone = Shift::new(black_box(semitones)).unwrap_or(Shift::MAX);
    let starts = |tick| tick == 0 && semitones > 0.0;
    match black_box(preset.sound) {
        Sound::Kick(kind, settings) => {
            let mut moved = settings;
            moved.click_tone = tone;
            let steps = [settings, if semitones > 0.0 { moved } else { settings }];
            let mut kick = Kick::new(kind, 1, settings);
            render(drive, |output, tick| {
                if starts(tick) {
                    kick = Kick::new(kind, 1, settings);
                } else {
                    kick.set(steps[tick % 2]);
                }
                kick.render(output);
            });
        }
        Sound::Snare(kind, settings) => {
            let mut moved = settings;
            moved.noise_tone = tone;
            let steps = [settings, if semitones > 0.0 { moved } else { settings }];
            let mut snare = Snare::new(kind, 1, settings);
            render(drive, |output, tick| {
                if starts(tick) {
                    snare = Snare::new(kind, 1, settings);
                } else {
                    snare.set(steps[tick % 2]);
                }
                snare.render(output);
            });
        }
        Sound::Metal(kind, settings) => {
            let mut moved = settings;
            (moved.tone, moved.low_cut) = (tone, tone);
            let steps = [settings, if semitones > 0.0 { moved } else { settings }];
            let squares: [f32; TICK] = array::from_fn(|place| if place < 16 { 1.0 } else { 0.0 });
            let mut metal = Metal::new(kind, 1, settings);
            render(drive, |output, tick| {
                if starts(tick) {
                    metal = Metal::new(kind, 1, settings);
                } else {
                    metal.set(steps[tick % 2]);
                }
                metal.render(black_box(&squares), output);
            });
        }
        Sound::Clap(kind, settings) => {
            let mut moved = settings;
            (moved.tone, moved.low_cut) = (tone, tone);
            let steps = [settings, if semitones > 0.0 { moved } else { settings }];
            let mut clap = Clap::new(kind, 1, settings);
            render(drive, |output, tick| {
                if starts(tick) {
                    clap = Clap::new(kind, 1, settings);
                } else {
                    clap.set(steps[tick % 2]);
                }
                clap.render(output);
            });
        }
        _ => {}
    }
}
