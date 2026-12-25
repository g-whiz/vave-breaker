use vave_kernels::{Digest, EngineMemory, Event, load::PartialLoad};
use vave_ram_timing::{BLOCKS_PER_COMMAND, Measurement, StageRecorder, StageTimes};

use crate::{clock::Clock, sampler::Sampler};

/// A load that runs over several commands. Its audio state is in [`EngineMemory`], and
/// everything else that has to stay between two commands is here.
pub(crate) struct Progress {
    /// The number of the case, and of the commands that it has had.
    running: Option<(usize, u32)>,
    sampler: Sampler,
    recorder: StageRecorder,
    digest: Digest,
}

impl Progress {
    pub(crate) const fn new() -> Self {
        Self {
            running: None,
            sampler: Sampler::new(true),
            recorder: StageRecorder::new(),
            digest: Digest::new(),
        }
    }

    /// Lets the next command of a load start it again, because another case uses the
    /// memory.
    pub(crate) const fn forget(&mut self) {
        self.running = None;
    }

    /// Runs the next of `commands` commands of the case `index` and returns what all of
    /// them measured. The first one sets the load up, and each other one renders a few
    /// blocks. A command more than that changes nothing, because the computer sends a
    /// command again if its answer was lost.
    pub(crate) fn step(
        &mut self,
        (index, load, commands): (usize, PartialLoad, u32),
        clock: &Clock,
        memory: &mut EngineMemory<'_>,
    ) -> (Measurement, StageTimes) {
        match self.running {
            Some((case, done)) if case == index => {
                if done < commands {
                    self.render(load, clock, memory);
                    self.running = Some((index, done + 1));
                }
            }
            _ => {
                load.start(memory);
                *self = Self {
                    running: Some((index, 1)),
                    ..Self::new()
                };
            }
        }
        let mut measurement = self.sampler.clone().finish();
        measurement.digest = self.digest.value();
        (measurement, self.recorder.times())
    }

    fn render(&mut self, load: PartialLoad, clock: &Clock, memory: &mut EngineMemory<'_>) {
        let Self {
            sampler,
            recorder,
            digest,
            ..
        } = self;
        sampler.use_clock(clock);
        load.render(memory, BLOCKS_PER_COMMAND, &mut |event| match event {
            Event::BlockStart => sampler.start(),
            Event::StageEnd(stage) => recorder.add(stage, sampler.mark()),
            Event::Result(word) => {
                sampler.stop_at_mark();
                recorder.end_block();
                digest.add(word);
            }
            Event::CallEnd(_) => {}
        });
    }
}
