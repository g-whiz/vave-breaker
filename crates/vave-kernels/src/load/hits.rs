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

use super::{Cores, LoadKernel, SetUp, Stage, StagedProcess};
use crate::Kernel;

/// The kernels that render one drum hit of each model, first with fixed settings and then
/// with settings that change in each control tick.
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
        (24, 0x594d_d4bf_3b8c_bd48),
    ),
    hit(
        "hit-snare-moving",
        |_, _, drive| {
            play(&presets::SNARE_909, 1.0, drive);
        },
        (24, 0x3801_2e26_e6e3_7fa3),
    ),
    hit(
        "hit-hat-moving",
        |_, _, drive| {
            play(&presets::OPEN_HAT_808, 1.0, drive);
        },
        (24, 0x8272_8ee5_7ce0_c105),
    ),
    hit(
        "hit-cymbal-moving",
        |_, _, drive| {
            play(&presets::CYMBAL_808, 1.0, drive);
        },
        (24, 0x1d84_2017_7892_e757),
    ),
    hit(
        "hit-cowbell-moving",
        |_, _, drive| {
            play(&presets::COWBELL_808, 1.0, drive);
        },
        (24, 0x595a_fccf_6e15_94bf),
    ),
    hit(
        "hit-clap-moving",
        |_, _, drive| {
            play(&presets::CLAP_808, 1.0, drive);
        },
        (24, 0x2f5a_9077_cf7d_18a8),
    ),
];

const TICK: usize = TICK_FRAMES as usize;

const fn hit(name: &'static str, set_up: SetUp, known: (usize, u64)) -> Kernel {
    Kernel::from_load(name, LoadKernel::new(set_up, Cores::Either), known)
}

/// Renders the left channel in control ticks, whose number `tick` gets modulo 2.
fn render(
    drive: &mut dyn FnMut(&mut StagedProcess<'_>),
    mut tick: impl FnMut(&mut [f32; TICK], usize),
) {
    drive(&mut |left, _, observe| {
        for (number, output) in left.as_chunks_mut().0.iter_mut().enumerate() {
            tick(output, number % 2);
        }
        observe(Stage::Drums);
    });
}

/// Plays a preset whose tone moves by `semitones` and back in turn.
fn play(preset: &Preset, semitones: f32, drive: &mut dyn FnMut(&mut StagedProcess<'_>)) {
    let tone = Shift::new(black_box(semitones)).unwrap_or(Shift::MAX);
    match black_box(preset.sound) {
        Sound::Kick(kind, settings) => {
            let mut moved = settings;
            moved.click_tone = tone;
            let steps = [settings, if semitones > 0.0 { moved } else { settings }];
            let mut kick = Kick::new(kind, 1, settings);
            render(drive, |output, step| {
                kick.set(steps[step]);
                kick.render(output);
            });
        }
        Sound::Snare(kind, settings) => {
            let mut moved = settings;
            moved.noise_tone = tone;
            let steps = [settings, if semitones > 0.0 { moved } else { settings }];
            let mut snare = Snare::new(kind, 1, settings);
            render(drive, |output, step| {
                snare.set(steps[step]);
                snare.render(output);
            });
        }
        Sound::Metal(kind, settings) => {
            let mut moved = settings;
            (moved.tone, moved.low_cut) = (tone, tone);
            let steps = [settings, if semitones > 0.0 { moved } else { settings }];
            let squares: [f32; TICK] = array::from_fn(|place| if place < 16 { 1.0 } else { 0.0 });
            let mut metal = Metal::new(kind, 1, settings);
            render(drive, |output, step| {
                metal.set(steps[step]);
                metal.render(black_box(&squares), output);
            });
        }
        Sound::Clap(kind, settings) => {
            let mut moved = settings;
            (moved.tone, moved.low_cut) = (tone, tone);
            let steps = [settings, if semitones > 0.0 { moved } else { settings }];
            let mut clap = Clap::new(kind, 1, settings);
            render(drive, |output, step| {
                clap.set(steps[step]);
                clap.render(output);
            });
        }
        _ => {}
    }
}
