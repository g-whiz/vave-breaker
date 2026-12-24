use vave_dsp::gate::{Attack, Floor, Gate, Hold, Release, Threshold};
use vave_mod::Place;

use crate::{
    GATE, TickBuffer,
    context::{ParameterTable, TickContext, limited, table_size},
};

type Table = ParameterTable<{ table_size(&GATE) }>;

const THRESHOLD: u8 = 1;
const FLOOR: u8 = 2;
const ATTACK: u8 = 3;
const HOLD: u8 = 4;
const RELEASE: u8 = 5;

#[derive(Clone, Debug)]
pub(crate) struct GateInsert {
    table: Table,
    gate: Gate,
}

impl GateInsert {
    pub(super) fn new(context: &TickContext<'_>, place: Place) -> Self {
        let table = Table::new(context.modulation().patch(), place);
        let (threshold, floor, attack, hold, release) = read(&table, context);
        Self {
            table,
            gate: Gate::new(threshold, floor, attack, hold, release),
        }
    }

    pub(super) fn set(&mut self, context: &TickContext<'_>) {
        let (threshold, floor, attack, hold, release) = read(&self.table, context);
        self.gate.set(threshold, floor, attack, hold, release);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.gate.process(left, right);
    }
}

fn read(table: &Table, context: &TickContext<'_>) -> (Threshold, Floor, Attack, Hold, Release) {
    let value = |number| table.track_value(context.modulation(), number);
    (
        limited!(Threshold, decibels, value(THRESHOLD)),
        limited!(Floor, value, value(FLOOR)),
        limited!(Attack, milliseconds, 1000.0 * value(ATTACK)),
        limited!(Hold, milliseconds, 1000.0 * value(HOLD)),
        limited!(Release, milliseconds, 1000.0 * value(RELEASE)),
    )
}
