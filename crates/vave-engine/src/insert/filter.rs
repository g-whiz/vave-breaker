use vave_dsp::filter::{Cutoff, Filter, Output, Resonance};
use vave_mod::Place;

use crate::{
    FILTER, TickBuffer,
    context::{ParameterTable, TickContext, filter_output, limited, table_size},
};

type Table = ParameterTable<{ table_size(&FILTER) }>;

const TYPE: u8 = 1;
const CUTOFF: u8 = 2;
const RESONANCE: u8 = 3;

#[derive(Clone, Debug)]
pub(crate) struct FilterInsert {
    table: Table,
    output: Output,
    filter: Filter,
}

impl FilterInsert {
    pub(super) fn new(context: &TickContext<'_>, place: Place) -> Self {
        let table = Table::new(context.modulation().patch(), place);
        let (output, cutoff, resonance) = read(table, context);
        Self {
            table,
            output,
            filter: Filter::new(output, cutoff, resonance),
        }
    }

    /// Returns whether `Type` still has the value with which the effect was created.
    pub(super) fn keeps_type(&self, context: &TickContext<'_>) -> bool {
        read(self.table, context).0 == self.output
    }

    pub(super) fn set(&mut self, context: &TickContext<'_>) {
        let (output, cutoff, resonance) = read(self.table, context);
        self.filter.set(output, cutoff, resonance);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.filter.process(left, right);
    }
}

fn read(table: Table, context: &TickContext<'_>) -> (Output, Cutoff, Resonance) {
    let value = |number| table.track_value(context.modulation(), number);
    (
        filter_output(value(TYPE)),
        limited!(Cutoff, hertz, value(CUTOFF)),
        limited!(Resonance, value, value(RESONANCE)),
    )
}
