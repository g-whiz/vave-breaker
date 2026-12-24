use vave_dsp::{
    Frequency,
    ring_modulator::{Mix, RingModulator},
};
use vave_mod::Place;

use crate::{
    RING_MODULATOR, TickBuffer,
    context::{ParameterTable, TickContext, limited, table_size},
};

type Table = ParameterTable<{ table_size(&RING_MODULATOR) }>;

const FREQUENCY: u8 = 1;
const MIX: u8 = 2;

#[derive(Clone, Debug)]
pub(crate) struct RingModulatorInsert {
    table: Table,
    modulator: RingModulator,
}

impl RingModulatorInsert {
    pub(super) fn new(context: &TickContext<'_>, place: Place) -> Self {
        let table = Table::new(context.modulation().patch(), place);
        let (frequency, mix) = read(table, context);
        Self {
            table,
            modulator: RingModulator::new(frequency, mix),
        }
    }

    pub(super) fn set(&mut self, context: &TickContext<'_>) {
        let (frequency, mix) = read(self.table, context);
        self.modulator.set(frequency, mix);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.modulator.process(left, right);
    }
}

fn read(table: Table, context: &TickContext<'_>) -> (Frequency, Mix) {
    let value = |number| table.track_value(context.modulation(), number);
    (
        limited!(Frequency, hertz, value(FREQUENCY)),
        limited!(Mix, value, value(MIX)),
    )
}
