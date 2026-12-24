/// A key of the keyboard, from F3 on the left to G5 on the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(u8);

impl Key {
    /// The number of keys.
    pub const COUNT: u8 = 27;
    /// The MIDI number of the leftmost key.
    pub(crate) const FIRST_NOTE: u8 = 53;

    const WHITE: [u8; 16] = [0, 2, 4, 6, 7, 9, 11, 12, 14, 16, 18, 19, 21, 23, 24, 26];
    const BLACK: [u8; 11] = [1, 3, 5, 8, 10, 13, 15, 17, 20, 22, 25];

    /// Returns the key with this number, counted from the left from 0.
    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        if number < Self::COUNT {
            Some(Self(number))
        } else {
            None
        }
    }

    /// Returns the white key with this number, counted from the left from 0.
    #[must_use]
    pub fn white(number: u8) -> Option<Self> {
        Self::WHITE.get(usize::from(number)).copied().map(Self)
    }

    /// Returns the black key with this number, counted from the left from 0.
    #[must_use]
    pub fn black(number: u8) -> Option<Self> {
        Self::BLACK.get(usize::from(number)).copied().map(Self)
    }

    /// Returns every key, from left to right.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..Self::COUNT).map(Self)
    }

    /// Returns the number of the key, counted from the left from 0.
    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }

    pub(crate) fn place(self) -> Place {
        for number in 0..Self::COUNT {
            if Self::black(number) == Some(self) {
                return Place::Black(number);
            }
            if Self::white(number) == Some(self) {
                return Place::White(number);
            }
        }
        Place::White(0)
    }
}

/// The place of a key among those of its colour, counted from the left from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    White(u8),
    Black(u8),
}

/// A button of the device.
#[expect(
    clippy::exhaustive_enums,
    reason = "the device has no other buttons, and its driver matches all of them"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    /// The button OCT-.
    OctaveDown,
    /// The button OCT+.
    OctaveUp,
    /// The button FX.
    Fx,
    /// The button SEL.
    Sel,
    /// The button ENV.
    Env,
    /// The button LFO.
    Lfo,
    /// The button EDIT.
    Edit,
    /// The button GLO.
    Glo,
    /// The button HOME.
    Home,
    /// The button SAVE.
    Save,
    /// The button ARP.
    Arp,
    /// The button SEQ.
    Seq,
    /// The button PLAY/STOP.
    Play,
    /// The button REC.
    Rec,
}

/// An endless knob of the device.
#[expect(
    clippy::exhaustive_enums,
    reason = "the device has no other knobs, and its driver matches all of them"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    /// The knob SELECT.
    Select,
    /// The knob PRESETS.
    Presets,
    /// The knob ALGORITHM.
    Algorithm,
    /// The knob 1.
    One,
    /// The knob 2.
    Two,
    /// The knob 3.
    Three,
    /// The knob 4.
    Four,
}

/// A control that can be held.
#[expect(
    clippy::exhaustive_enums,
    reason = "the device has only keys and buttons to hold"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    /// A key of the keyboard.
    Key(Key),
    /// A button.
    Button(Button),
}

/// Something that the user does with a control.
#[expect(
    clippy::exhaustive_enums,
    reason = "a caller creates events and never matches them"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// A key or a button goes down.
    Press(Control),
    /// A key or a button goes up.
    Release(Control),
    /// A knob turns by a number of detents, clockwise if it is positive.
    Turn(Knob, i8),
}

/// A count of milliseconds, which wraps around.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Time(u32);

impl Time {
    /// Creates a time.
    #[must_use]
    pub const fn from_millis(millis: u32) -> Self {
        Self(millis)
    }

    /// Returns the number of milliseconds since an earlier time.
    #[must_use]
    pub const fn millis_since(self, earlier: Self) -> u32 {
        self.0.wrapping_sub(earlier.0)
    }

    /// Returns whether something that blinks is on now.
    pub(crate) const fn is_blink_on(self) -> bool {
        (self.0 / 250).is_multiple_of(2)
    }
}

/// The lights of the keys and buttons that are on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Lights([u32; 2]);

impl Lights {
    /// Returns whether the light of a control is on.
    #[must_use]
    pub fn is_on(self, control: Control) -> bool {
        let [word, bit] = place(control);
        self.0[word] & (1 << bit) != 0
    }

    /// Returns the lights as words, for a place that holds only numbers.
    #[must_use]
    pub const fn to_words(self) -> [u32; 2] {
        self.0
    }

    /// Returns the lights that [`to_words`](Self::to_words) gave.
    #[must_use]
    pub const fn from_words(words: [u32; 2]) -> Self {
        Self(words)
    }

    pub(crate) fn switch_on(&mut self, control: Control) {
        let [word, bit] = place(control);
        self.0[word] |= 1 << bit;
    }
}

/// Returns the word and the bit of a light.
fn place(control: Control) -> [usize; 2] {
    match control {
        Control::Key(key) => [0, usize::from(key.0)],
        Control::Button(button) => [1, button as usize],
    }
}
