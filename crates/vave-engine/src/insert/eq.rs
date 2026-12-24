use vave_dsp::eq::{BandFrequency, Eq, Gain, Peak, Quality, Shelf};
use vave_mod::Place;

use crate::{
    EQ, TickBuffer,
    context::{ParameterTable, TickContext, limited, table_size},
};

type Table = ParameterTable<{ table_size(&EQ) }>;

/// The first number of each band, which is that of its frequency. The gain and the quality
/// factor follow it.
const LOW: u8 = 1;
const FIRST: u8 = 3;
const SECOND: u8 = 6;
const HIGH: u8 = 9;

#[derive(Clone, Debug)]
pub(crate) struct EqInsert {
    table: Table,
    eq: Eq,
}

impl EqInsert {
    pub(super) fn new(context: &TickContext<'_>, place: Place) -> Self {
        let table = Table::new(context.modulation().patch(), place);
        let (low, first, second, high) = read(&table, context);
        Self {
            table,
            eq: Eq::new(low, first, second, high),
        }
    }

    pub(super) fn set(&mut self, context: &TickContext<'_>) {
        let (low, first, second, high) = read(&self.table, context);
        self.eq.set(low, first, second, high);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.eq.process(left, right);
    }
}

fn read(table: &Table, context: &TickContext<'_>) -> (Shelf, Peak, Peak, Shelf) {
    let value = |number| table.track_value(context.modulation(), number);
    let frequency = |band| limited!(BandFrequency, hertz, value(band));
    let gain = |band| limited!(Gain, decibels, value(band + 1));
    let quality = |band| limited!(Quality, value, value(band + 2));
    let shelf = |band| Shelf::new(frequency(band), gain(band));
    let peak = |band| Peak::new(frequency(band), gain(band), quality(band));
    (shelf(LOW), peak(FIRST), peak(SECOND), shelf(HIGH))
}
