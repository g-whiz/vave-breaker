use vave_dsp::{
    StereoGain, TICK_FRAMES,
    delay::{Delay, Feedback, Time},
    limiter::Limiter,
    reverb::{Decay, Reverb},
};
use vave_engine::{TickBuffer, note::pan_gains};
use vave_mod::Amount;
use vave_seq::{TRACKS, TrackIndex};
use vave_ui::{Mixer, MixerRow, Send, Session};

/// Three sixteenths at 165 BPM, in frames.
const DELAY_FRAMES: f32 = 12_032.0;
const DELAY_LINE: usize = 12_288;
const TICK: usize = TICK_FRAMES as usize;

/// The lines of the delay and the reverb.
#[derive(Debug)]
pub(crate) struct Lines {
    delay: [i16; DELAY_LINE],
    reverb: [i16; Reverb::LINE_SAMPLES],
}

impl Lines {
    #[expect(
        clippy::large_stack_arrays,
        reason = "a static or the heap takes the value, and no stack of the device holds it"
    )]
    pub(crate) const fn new() -> Self {
        Self {
            delay: [0; DELAY_LINE],
            reverb: [0; Reverb::LINE_SAMPLES],
        }
    }
}

type Stereo = [TickBuffer; 2];

#[derive(Debug)]
pub(crate) struct Bus {
    channels: [StereoGain; TRACKS],
    sends: [[StereoGain; 2]; TRACKS],
    delay: Delay,
    reverb: Reverb,
    limiter: Limiter,
    volume: StereoGain,
    peaks: [f32; TRACKS],
    main: Stereo,
    sent: [Stereo; 2],
    lines: &'static mut Lines,
}

impl Bus {
    pub(crate) fn new(lines: &'static mut Lines) -> Self {
        let silent = StereoGain::new(0.0, 0.0);
        Self {
            channels: [silent; TRACKS],
            sends: [[silent; 2]; TRACKS],
            delay: Delay::new(
                Time::new(DELAY_FRAMES).unwrap_or(Time::MIN),
                Feedback::new(0.45).unwrap_or(Feedback::MIN),
            ),
            reverb: Reverb::new(Decay::new(2.2).unwrap_or(Decay::MIN)),
            limiter: Limiter::new(),
            volume: StereoGain::new(1.0, 1.0),
            peaks: [0.0; TRACKS],
            main: [[0.0; TICK]; 2],
            sent: [[[0.0; TICK]; 2]; 2],
            lines,
        }
    }

    pub(crate) fn set_volume(&mut self, volume: f32) {
        self.volume.set(volume * volume, volume * volume);
    }

    /// Moves the gains to the values of `mixer` over the next tick.
    pub(crate) fn follow(&mut self, mixer: &Mixer) {
        for ((track, channel), sends) in TrackIndex::all()
            .zip(&mut self.channels)
            .zip(&mut self.sends)
        {
            let strip = mixer.strip(track);
            let square = |value: i16| {
                let share = f32::from(value) / 128.0;
                share * share
            };
            let level = if mixer.is_heard(track) {
                square(strip.value(MixerRow::Level))
            } else {
                0.0
            };
            let pan = f32::from(strip.value(MixerRow::Pan)) / 128.0;
            let [left, right] = pan_gains(pan, Amount::ZERO);
            channel.set(left * level, right * level);
            for (gain, send) in sends.iter_mut().zip([Send::Delay, Send::Reverb]) {
                gain.set(square(strip.send(send)), square(strip.send(send)));
            }
        }
    }

    /// Adds a tick of a track, which its buffers hold afterwards as the mixer plays it.
    pub(crate) fn add(&mut self, track: TrackIndex, left: &mut TickBuffer, right: &mut TickBuffer) {
        let number = usize::from(track.number());
        let (Some(channel), Some(sends), Some(peak)) = (
            self.channels.get_mut(number),
            self.sends.get_mut(number),
            self.peaks.get_mut(number),
        ) else {
            return;
        };
        channel.process(left, right);
        for samples in [&*left, &*right] {
            *peak = samples
                .iter()
                .fold(*peak, |peak, sample| peak.max(sample.abs()));
        }
        add(&mut self.main, [left, right]);
        for (gain, sent) in sends.iter_mut().zip(&mut self.sent) {
            let (mut left, mut right) = (*left, *right);
            gain.process(&mut left, &mut right);
            add(sent, [&left, &right]);
        }
    }

    /// Returns the finished tick, and starts the next one.
    pub(crate) fn finish(&mut self) -> Stereo {
        let [delayed, echoed] = &mut self.sent;
        let [left, right] = delayed;
        self.delay.process(left, right, &mut self.lines.delay);
        let [left, right] = echoed;
        self.reverb.process(left, right, &mut self.lines.reverb);
        for sent in &self.sent {
            add(&mut self.main, [&sent[0], &sent[1]]);
        }
        self.sent = [[[0.0; TICK]; 2]; 2];
        let mut main = core::mem::replace(&mut self.main, [[0.0; TICK]; 2]);
        let [left, right] = &mut main;
        self.volume.process(left, right);
        self.limiter.process(left, right);
        main
    }

    /// Hands the peaks since the last call to the meters.
    pub(crate) fn show_peaks(&mut self, session: &mut Session) {
        for (track, peak) in TrackIndex::all().zip(&mut self.peaks) {
            session.set_peak(track, core::mem::take(peak));
        }
    }
}

fn add(sum: &mut Stereo, input: [&TickBuffer; 2]) {
    for (sum, input) in sum.iter_mut().zip(input) {
        for (sum, sample) in sum.iter_mut().zip(input) {
            *sum += sample;
        }
    }
}
