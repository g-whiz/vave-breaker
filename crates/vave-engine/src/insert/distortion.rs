use vave_dsp::{
    StereoGain,
    distortion::{Distortion, Drive},
};
use vave_mod::Place;

use crate::{
    DISTORTION, TickBuffer,
    context::{ParameterTable, TickContext, limited, table_size},
};

type Table = ParameterTable<{ table_size(&DISTORTION) }>;

const DRIVE: u8 = 1;
const LEVEL: u8 = 2;

#[derive(Clone, Debug)]
pub(crate) struct DistortionInsert {
    table: Table,
    distortion: Distortion,
    level: StereoGain,
}

impl DistortionInsert {
    pub(super) fn new(context: &TickContext<'_>, place: Place) -> Self {
        let table = Table::new(context.modulation().patch(), place);
        let (drive, level) = read(table, context);
        Self {
            table,
            distortion: Distortion::new(drive),
            level: StereoGain::new(level, level),
        }
    }

    pub(super) fn set(&mut self, context: &TickContext<'_>) {
        let (drive, level) = read(self.table, context);
        self.distortion.set(drive);
        self.level.set(level, level);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.distortion.process(left, right);
        self.level.process(left, right);
    }
}

fn read(table: Table, context: &TickContext<'_>) -> (Drive, f32) {
    let value = |number| table.track_value(context.modulation(), number);
    (limited!(Drive, decibels, value(DRIVE)), value(LEVEL))
}
