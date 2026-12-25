use core::array;

use vave_dsp::{Switch, TICK_FRAMES};
use vave_seq::{BLOCK_FRAMES, TICKS, TRACKS};

use super::{Performance, values::Values};
use crate::{StereoBlock, TrackAudio};

const POINT: usize = Switch::POINT_FRAMES as usize;

/// The number of parts of the curve in a tick.
const PARTS_OF_TICK: u16 = TICK_FRAMES / Switch::POINT_FRAMES;

const _: () = assert!(
    BLOCK_FRAMES as usize == PARTS_OF_TICK as usize * POINT * TICKS,
    "a tick consists of whole parts of the curve"
);

type Part = [f32; POINT];

/// The number of places to which a track goes: the master, the delay, and the reverb.
const BUSES: usize = 3;

/// The first part of the mixer, which adds the tracks to the master, the delay, and the
/// reverb.
///
/// A mute, a solo, and a throw move the gains of their tracks along the curve of a
/// [`Switch`], so none of them clicks. They act on what the shared effects hear and not on
/// the effects, whose sound rings on.
#[derive(Clone, Debug)]
pub struct Sum {
    pub(super) mutes: Values<8, TRACKS>,
    /// How each track goes to the buses, or `None` before the first block.
    strips: Option<[Strip; TRACKS]>,
    /// The gains of all tracks in each bus, in the last frame.
    gains: [[f32; TRACKS]; BUSES],
    dry: StereoBlock,
    delay: StereoBlock,
    reverb: StereoBlock,
}

/// How a track goes to the buses.
#[derive(Clone, Copy, Debug)]
struct Strip {
    /// Whether the track is heard.
    gate: Switch,
    /// Whether the track goes to the delay and to the reverb at full level.
    throws: [Switch; 2],
    /// The gains of the gate and of both throws in the last frame.
    levels: [f32; BUSES],
    /// The sends of the track in the last frame.
    sends: [f32; 2],
}

impl Strip {
    fn new(is_heard: bool, throws: [bool; 2], sends: [f32; 2]) -> Self {
        let (mut gate, mut throws) = (Switch::new(is_heard), throws.map(Switch::new));
        let levels = [gate.advance(), throws[0].advance(), throws[1].advance()];
        Self {
            gate,
            throws,
            levels,
            sends,
        }
    }

    fn set(&mut self, is_heard: bool, throws: [bool; 2]) {
        self.gate.set(is_heard);
        self.throws[0].set(throws[0]);
        self.throws[1].set(throws[1]);
    }

    /// Moves one part of the curve ahead. The sends reach `ends` in a straight line after
    /// `parts_left` parts. The last part takes `ends` as they are, so a send that is not
    /// finite is gone with the next one.
    fn advance(&mut self, ends: [f32; 2], parts_left: u16) {
        let [delay, reverb] = &mut self.throws;
        if !(self.gate.is_resting() && delay.is_resting() && reverb.is_resting()) {
            self.levels = [self.gate.advance(), delay.advance(), reverb.advance()];
        }
        if parts_left == 1 {
            self.sends = ends;
            return;
        }
        let remaining = 1.0 - 1.0 / f32::from(parts_left);
        self.sends[0] = ends[0] - (ends[0] - self.sends[0]) * remaining;
        self.sends[1] = ends[1] - (ends[1] - self.sends[1]) * remaining;
    }

    fn gains(&self) -> [f32; BUSES] {
        let [gate, delay, reverb] = self.levels;
        let send = |throw: f32, send: f32| gate * (send + throw * (1.0 - send));
        [
            gate,
            send(delay, self.sends[0]),
            send(reverb, self.sends[1]),
        ]
    }
}

impl Sum {
    pub(super) const fn new() -> Self {
        Self {
            mutes: Values::new(),
            strips: None,
            gains: [[0.0; TRACKS]; BUSES],
            dry: StereoBlock::SILENT,
            delay: StereoBlock::SILENT,
            reverb: StereoBlock::SILENT,
        }
    }

    /// Adds the block of every track.
    ///
    /// The function is safe to call in the audio path.
    pub fn run(&mut self, tracks: [&TrackAudio; TRACKS], performance: &Performance) {
        let mutes = self.mutes.get();
        let states: [_; TRACKS] = array::from_fn(|track| {
            let is_mute = mutes.get(track).is_some_and(|mute| *mute > 0.5);
            let throws = performance.throws.get(track).copied().unwrap_or_default();
            (!is_mute && performance.is_heard(track), throws)
        });
        if self.strips.is_none() {
            let strips = array::from_fn(|track| {
                let (is_heard, throws) = states[track];
                Strip::new(is_heard, throws, tracks[track].sends[0])
            });
            self.gains = gains_of(&strips);
            self.strips = Some(strips);
        }
        let Some(strips) = &mut self.strips else {
            return;
        };
        for (strip, (is_heard, throws)) in strips.iter_mut().zip(states) {
            strip.set(is_heard, throws);
        }

        let mut part = 0;
        for tick in 0..TICKS {
            for parts_left in (1..=PARTS_OF_TICK).rev() {
                for (strip, track) in strips.iter_mut().zip(tracks) {
                    strip.advance(track.sends[tick], parts_left);
                }
                let after = gains_of(strips);
                let lefts = tracks.map(|track| part_of(track.left.as_flattened(), part));
                let rights = tracks.map(|track| part_of(track.right.as_flattened(), part));
                let buses = [&mut self.dry, &mut self.delay, &mut self.reverb];
                for ((bus, before), after) in buses.into_iter().zip(&self.gains).zip(&after) {
                    if let Some(output) = parts_mut(&mut bus.left).get_mut(part) {
                        mix(lefts, before, after, output);
                    }
                    if let Some(output) = parts_mut(&mut bus.right).get_mut(part) {
                        mix(rights, before, after, output);
                    }
                }
                self.gains = after;
                part += 1;
            }
        }
    }

    /// Returns the sum of the tracks for the master.
    #[must_use]
    pub const fn dry(&self) -> &StereoBlock {
        &self.dry
    }

    /// Returns what the tracks send to the delay.
    #[must_use]
    pub const fn delay(&self) -> &StereoBlock {
        &self.delay
    }

    /// Returns what the tracks send to the reverb.
    #[must_use]
    pub const fn reverb(&self) -> &StereoBlock {
        &self.reverb
    }
}

/// Returns the gains of all tracks in each bus.
fn gains_of(strips: &[Strip; TRACKS]) -> [[f32; TRACKS]; BUSES] {
    let [first, second, third, fourth] = strips;
    let (a, b, c, d) = (first.gains(), second.gains(), third.gains(), fourth.gains());
    [
        [a[0], b[0], c[0], d[0]],
        [a[1], b[1], c[1], d[1]],
        [a[2], b[2], c[2], d[2]],
    ]
}

fn parts_mut(samples: &mut [f32; BLOCK_FRAMES as usize]) -> &mut [Part] {
    samples.as_chunks_mut().0
}

fn part_of(samples: &[f32], part: usize) -> &Part {
    samples.as_chunks().0.get(part).unwrap_or(&[0.0; POINT])
}

/// Writes the sum of `inputs` over `output`, while their gains move from those `before` the
/// part to those `after` it in straight lines.
#[expect(
    clippy::float_cmp,
    reason = "gains that differ at all need the slowest loop"
)]
fn mix(inputs: [&Part; TRACKS], before: &[f32; TRACKS], after: &[f32; TRACKS], output: &mut Part) {
    let [mut a, mut b, mut c, mut d] = *before;
    if before != after {
        let step =
            |before: f32, after: f32| (after - before) * (1.0 / f32::from(Switch::POINT_FRAMES));
        let steps = [
            step(a, after[0]),
            step(b, after[1]),
            step(c, after[2]),
            step(d, after[3]),
        ];
        put(inputs, output, |first, second, third, fourth| {
            a += steps[0];
            b += steps[1];
            c += steps[2];
            d += steps[3];
            a * first + b * second + c * third + d * fourth
        });
    } else if *after == [1.0; TRACKS] {
        put(inputs, output, |first, second, third, fourth| {
            first + second + third + fourth
        });
    } else if *after == [0.0; TRACKS] {
        output.fill(0.0);
    } else {
        put(inputs, output, |first, second, third, fourth| {
            a * first + b * second + c * third + d * fourth
        });
    }
}

/// Writes what `sum` makes of each frame over `output`.
#[inline]
fn put(
    [first, second, third, fourth]: [&Part; TRACKS],
    output: &mut Part,
    mut sum: impl FnMut(f32, f32, f32, f32) -> f32,
) {
    let first = first
        .as_chunks::<4>()
        .0
        .iter()
        .zip(second.as_chunks::<4>().0);
    let third = third
        .as_chunks::<4>()
        .0
        .iter()
        .zip(fourth.as_chunks::<4>().0);
    let outputs = output.as_chunks_mut::<4>().0;
    for (output, ((a, b), (c, d))) in outputs.iter_mut().zip(first.zip(third)) {
        output[0] = sum(a[0], b[0], c[0], d[0]);
        output[1] = sum(a[1], b[1], c[1], d[1]);
        output[2] = sum(a[2], b[2], c[2], d[2]);
        output[3] = sum(a[3], b[3], c[3], d[3]);
    }
}
