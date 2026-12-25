use vave_dsp::gate::{Attack, Floor, Gate, Hold, Release, Threshold};
use vave_mod::Place;

use crate::{
    GATE, TickBuffer,
    context::{ParameterTable, TickContext, table_size},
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

    pub(super) fn start_from(&mut self, left: &TickBuffer, right: &TickBuffer) {
        self.gate.start_from(left, right);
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
        Threshold::limited(value(THRESHOLD)),
        Floor::limited(value(FLOOR)),
        Attack::limited(1000.0 * value(ATTACK)),
        Hold::limited(1000.0 * value(HOLD)),
        Release::limited(1000.0 * value(RELEASE)),
    )
}
