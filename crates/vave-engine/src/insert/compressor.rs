use vave_dsp::compressor::{Attack, Compressor, Knee, Makeup, Ratio, Release, Threshold};
use vave_mod::Place;

use crate::{
    COMPRESSOR, TickBuffer,
    context::{ParameterTable, TickContext, table_size},
};

type Table = ParameterTable<{ table_size(&COMPRESSOR) }>;

const THRESHOLD: u8 = 1;
const RATIO: u8 = 2;
const KNEE: u8 = 3;
const ATTACK: u8 = 4;
const RELEASE: u8 = 5;
const MAKEUP: u8 = 6;

#[derive(Clone, Debug)]
pub(crate) struct CompressorInsert {
    table: Table,
    compressor: Compressor,
}

impl CompressorInsert {
    pub(super) fn new(context: &TickContext<'_>, place: Place) -> Self {
        let table = Table::new(context.modulation().patch(), place);
        let (threshold, ratio, knee, attack, release, makeup) = read(&table, context);
        Self {
            table,
            compressor: Compressor::new(threshold, ratio, knee, attack, release, makeup),
        }
    }

    pub(super) fn start_from(&mut self, left: &TickBuffer, right: &TickBuffer) {
        self.compressor.start_from(left, right);
    }

    pub(super) fn set(&mut self, context: &TickContext<'_>) {
        let (threshold, ratio, knee, attack, release, makeup) = read(&self.table, context);
        self.compressor
            .set(threshold, ratio, knee, attack, release, makeup);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.compressor.process(left, right);
    }
}

fn read(
    table: &Table,
    context: &TickContext<'_>,
) -> (Threshold, Ratio, Knee, Attack, Release, Makeup) {
    let value = |number| table.track_value(context.modulation(), number);
    (
        Threshold::limited(value(THRESHOLD)),
        Ratio::limited(value(RATIO)),
        Knee::limited(value(KNEE)),
        Attack::limited(1000.0 * value(ATTACK)),
        Release::limited(1000.0 * value(RELEASE)),
        Makeup::limited(value(MAKEUP)),
    )
}
