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
    let is_moving = semitones > 0.0;
    match black_box(preset.sound) {
        Sound::Kick(kind, settings) => {
            let mut moved = settings;
            moved.click_tone = tone;
            let steps = [settings, if is_moving { moved } else { settings }];
            let start = |settings| Kick::new(kind, 1, settings);
            play_hit(drive, is_moving, steps, start, Kick::set, Kick::render);
        }
        Sound::Snare(kind, settings) => {
            let mut moved = settings;
            moved.noise_tone = tone;
            let steps = [settings, if is_moving { moved } else { settings }];
            let start = |settings| Snare::new(kind, 1, settings);
            play_hit(drive, is_moving, steps, start, Snare::set, Snare::render);
        }
        Sound::Metal(kind, settings) => {
            let mut moved = settings;
            (moved.tone, moved.low_cut) = (tone, tone);
            let steps = [settings, if is_moving { moved } else { settings }];
            let squares: [f32; TICK] = array::from_fn(|place| if place < 16 { 1.0 } else { 0.0 });
            let start = |settings| Metal::new(kind, 1, settings);
            play_hit(
                drive,
                is_moving,
                steps,
                start,
                Metal::set,
                |metal, output| {
                    metal.render(black_box(&squares), output);
                },
            );
        }
        Sound::Clap(kind, settings) => {
            let mut moved = settings;
            (moved.tone, moved.low_cut) = (tone, tone);
            let steps = [settings, if is_moving { moved } else { settings }];
            let start = |settings| Clap::new(kind, 1, settings);
            play_hit(drive, is_moving, steps, start, Clap::set, Clap::render);
        }
        _ => {}
    }
}

/// Plays a hit that takes the two settings in turn. With `restarts`, a new one takes its
/// place in every fourth block.
fn play_hit<H, S: Copy>(
    drive: &mut dyn FnMut(&mut StagedProcess<'_>),
    restarts: bool,
    settings: [S; 2],
    start: impl Fn(S) -> H,
    set: impl Fn(&mut H, S),
    render_hit: impl Fn(&mut H, &mut [f32]),
) {
    let mut hit = start(settings[0]);
    render(drive, |output, tick| {
        if restarts && tick == 0 {
            hit = start(settings[0]);
        } else {
            set(&mut hit, settings[tick % 2]);
        }
        render_hit(&mut hit, output);
    });
}
