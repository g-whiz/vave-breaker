use vave_dsp::{FadeOut, TICK_FRAMES, three_bit::Decoder};

use crate::{Recording, TickBuffer, chops::Chop};

/// The end of a chop after another one has taken its voice.
///
/// The chop goes on from where it is and fades out over [`FadeOut::FRAMES`] frames from
/// the start of a control tick. It reads no parameters any more.
///
/// # Examples
///
/// ```
/// use vave_dsp::{FadeOut, StereoGain, TICK_FRAMES, decoder::Speed, three_bit::Decoder};
/// use vave_engine::{Recording, SampleFormat, chops::Chop, voices::Tail};
///
/// let data = [0; 192];
/// let recordings = [Recording::new(SampleFormat::ThreeBit, &data, 44_100.0, 505, 1)?];
/// let mut tail = Tail::new();
/// let fade = StereoGain::new(0.5, 0.5).fade_out();
/// tail.start(Chop::new(0, 0, 505)?, Decoder::new(Speed::new(1.0)?), 1.0, fade);
///
/// let (mut left, mut right) = ([0.0; TICK_FRAMES as usize], [0.0; TICK_FRAMES as usize]);
/// for _ in 0..FadeOut::FRAMES / left.len() {
///     assert!(tail.is_sounding());
///     tail.add(&recordings, &mut left, &mut right);
/// }
/// assert!(!tail.is_sounding());
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug, Default)]
pub struct Tail(Option<Sounding>);

#[derive(Clone, Debug)]
struct Sounding {
    chop: Chop,
    decoder: Decoder,
    level: f32,
    fade: FadeOut,
}

impl Tail {
    /// Creates a tail that is silent until [`start`](Self::start).
    #[must_use]
    pub const fn new() -> Self {
        Self(None)
    }

    /// Lets a chop fade out from the next call of [`add`](Self::add) on, in place of the
    /// chop that the tail held.
    ///
    /// The caller calls the function before `add` in the tick in which the new note
    /// starts. A tail that begins a tick later can still sound when the next chop needs
    /// it, and is then cut off.
    ///
    /// `chop` names the recording among those that `add` gets, and its end. `level` is the
    /// present level of the envelope, which stays as it is, and `fade` starts from the
    /// present gains. All of them have to be finite. The function is safe to call in the
    /// audio path.
    pub fn start(&mut self, chop: Chop, decoder: Decoder, level: f32, fade: FadeOut) {
        self.0 = Some(Sounding {
            chop,
            decoder,
            level,
            fade,
        });
    }

    /// Adds the next tick of the chop to both channels.
    ///
    /// Nothing after the end of the chop sounds. The tail falls silent if its recording is
    /// missing or has another format. The function is safe to call in the audio path.
    pub fn add(
        &mut self,
        recordings: &[Recording<'_>],
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        let Some(sounding) = &mut self.0 else {
            return;
        };
        let place = usize::from(sounding.chop.recording());
        let Some(recording) = recordings.get(place) else {
            self.0 = None;
            return;
        };
        let mut samples: TickBuffer = [0.0; TICK_FRAMES as usize];
        let recording = recording.up_to(sounding.chop.end());
        let result = recording.render_three_bit(&mut sounding.decoder, &mut samples);
        for sample in &mut samples {
            *sample *= sounding.level;
        }
        sounding.fade.add(&samples, left, right);
        if result.is_err() || sounding.fade.is_over() {
            self.0 = None;
        }
    }

    /// Returns whether the chop still sounds.
    #[must_use]
    pub const fn is_sounding(&self) -> bool {
        self.0.is_some()
    }
}
