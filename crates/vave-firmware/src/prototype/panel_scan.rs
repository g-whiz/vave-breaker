//! The interrupt that scans the panel, and what it exchanges with the main loop.

use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicU32, Ordering},
};

use fm1::{
    panel::{self, Controls, Encoder, Leds, PianoKey, PlayLedState, Switch},
    time::{Alarm, Timer2, Timers},
};
use vave_recovery::PacketQueue;
use vave_ui::{Button, Control, Event, Key, Knob, Lights, Time};

use crate::vector;

// Half the recommended rate, because the emulator has to emulate each scan.
const SCAN_HZ: u32 = Controls::SCAN_HZ / 2;
const PERIOD: u32 = Timers::CRYSTAL_HZ / SCAN_HZ;
const SCANS_PER_MILLISECOND: u32 = SCAN_HZ / 1_000;

const PRESS: u8 = 0;
const RELEASE: u8 = 1;
const TURN: u8 = 2;
const VOLUME: u8 = 3;

const BUTTONS: [(panel::Button, Button); 14] = [
    (panel::Button::OctaveDown, Button::OctaveDown),
    (panel::Button::OctaveUp, Button::OctaveUp),
    (panel::Button::Fx, Button::Fx),
    (panel::Button::Sel, Button::Sel),
    (panel::Button::Env, Button::Env),
    (panel::Button::Lfo, Button::Lfo),
    (panel::Button::Edit, Button::Edit),
    (panel::Button::Glo, Button::Glo),
    (panel::Button::Home, Button::Home),
    (panel::Button::Save, Button::Save),
    (panel::Button::Arp, Button::Arp),
    (panel::Button::Seq, Button::Seq),
    (panel::Button::Play, Button::Play),
    (panel::Button::Rec, Button::Rec),
];
const KNOBS: [(Encoder, Knob); 7] = [
    (Encoder::Select, Knob::Select),
    (Encoder::Presets, Knob::Presets),
    (Encoder::Algorithm, Knob::Algorithm),
    (Encoder::Knob1, Knob::One),
    (Encoder::Knob2, Knob::Two),
    (Encoder::Knob3, Knob::Three),
    (Encoder::Knob4, Knob::Four),
];

/// What the panel reports to the main loop.
pub(crate) enum Input {
    Event(Event),
    /// The position of MASTER, from 0 to 1.
    Volume(f32),
}

/// The inputs in the form that [`encode`] gives them.
static INPUTS: PacketQueue<64> = PacketQueue::new();
static MILLIS: AtomicU32 = AtomicU32::new(0);
static LIGHTS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

struct Service {
    alarm: Alarm,
    controls: Controls,
    leds: Leds,
    /// What `leds` shows, or nothing at the start.
    lights: Option<[u32; 2]>,
    scans: u32,
}

struct Shared(UnsafeCell<Option<Service>>);

#[expect(
    unsafe_code,
    reason = "an interrupt handler reaches its data only through a static"
)]
// SAFETY: `start` fills the cell before it enables the interrupt, and from then
// on only the handler uses it. Both run on CPU0, and the handler does not
// interrupt itself.
unsafe impl Sync for Shared {}

static SERVICE: Shared = Shared(UnsafeCell::new(None));

/// Starts the scans.
#[expect(unsafe_code, reason = "the handler is reached through a static")]
pub(crate) fn start(timer: Timer2, controls: Controls) {
    let mut alarm = timer.into_alarm();
    alarm.arm_after(PERIOD);
    let service = Service {
        alarm,
        controls,
        leds: Leds::default(),
        lights: None,
        scans: 0,
    };
    // SAFETY: There is one timer, so this runs once, and the interrupt is still
    // off, so nothing else uses the cell.
    unsafe { *SERVICE.0.get() = Some(service) };
    vector::enable_service();
}

/// Returns the time since the start.
pub(crate) fn now() -> Time {
    Time::from_millis(MILLIS.load(Ordering::Relaxed))
}

pub(crate) fn set_lights(lights: Lights) {
    for (word, lights) in LIGHTS.iter().zip(lights.to_words()) {
        word.store(lights, Ordering::Relaxed);
    }
}

/// Returns the oldest input that the main loop has not taken yet.
pub(crate) fn next_input() -> Option<Input> {
    let [kind, first, second, _] = INPUTS.pop()?;
    Some(match kind {
        TURN => {
            let (_, knob) = KNOBS.get(usize::from(first))?;
            Input::Event(Event::Turn(*knob, second.cast_signed()))
        }
        VOLUME => Input::Volume(f32::from(u16::from_be_bytes([first, second])) / 1023.0),
        PRESS => Input::Event(Event::Press(control(first)?)),
        _ => Input::Event(Event::Release(control(first)?)),
    })
}

fn control(number: u8) -> Option<Control> {
    match number.checked_sub(PianoKey::COUNT) {
        None => Key::new(number).map(Control::Key),
        Some(button) => {
            let (_, button) = BUTTONS.get(usize::from(button))?;
            Some(Control::Button(*button))
        }
    }
}

/// Returns the number that [`control`] turns back into the control.
fn number(switch: Switch) -> u8 {
    match switch {
        Switch::Piano(key) => key.index(),
        Switch::Button(button) => {
            let mut buttons = (PianoKey::COUNT..).zip(BUTTONS);
            let place = buttons.find(|(_, (other, _))| *other == button);
            place.map_or(u8::MAX, |(number, _)| number)
        }
    }
}

fn encode(event: panel::Event) -> Option<[u8; 4]> {
    Some(match event {
        panel::Event::Pressed(switch) => [PRESS, number(switch), 0, 0],
        panel::Event::Released(switch) => [RELEASE, number(switch), 0, 0],
        panel::Event::Turned { encoder, detents } => {
            let mut knobs = (0..).zip(KNOBS);
            let (place, _) = knobs.find(|(_, (other, _))| *other == encoder)?;
            [TURN, place, detents.cast_unsigned(), 0]
        }
        panel::Event::MasterChanged(level) => {
            let [high, low] = level?.raw().to_be_bytes();
            [VOLUME, high, low, 0]
        }
    })
}

impl Service {
    fn run(&mut self) {
        // Arming the alarm again also acknowledges the interrupt.
        self.alarm.arm_after(PERIOD);
        self.scans += 1;
        if self.scans == SCANS_PER_MILLISECOND {
            self.scans = 0;
            MILLIS.fetch_add(1, Ordering::Relaxed);
        }
        let Some(scan) = self.controls.scan(&self.leds) else {
            return;
        };
        for packet in scan.events().filter_map(encode) {
            INPUTS.push(packet);
        }
        let words = LIGHTS.each_ref().map(|word| word.load(Ordering::Relaxed));
        if self.lights == Some(words) {
            return;
        }
        self.lights = Some(words);
        let lights = Lights::from_words(words);
        for key in PianoKey::all() {
            let is_on = Key::new(key.index()).is_some_and(|key| lights.is_on(Control::Key(key)));
            self.leds.set(key, is_on);
        }
        for (button, control) in BUTTONS {
            let is_on = lights.is_on(Control::Button(control));
            if button == panel::Button::Play {
                self.leds.set_play(if is_on {
                    PlayLedState::Green
                } else {
                    PlayLedState::Red
                });
            } else {
                self.leds.set(button, is_on);
            }
        }
    }
}

#[expect(
    unsafe_code,
    reason = "an interrupt handler reaches its data only through a static"
)]
pub(crate) extern "C" fn handle() {
    // SAFETY: `start` filled the cell before it enabled the interrupt, only this
    // handler uses it now, and a handler does not interrupt itself.
    if let Some(service) = unsafe { &mut *SERVICE.0.get() } {
        service.run();
    }
}
