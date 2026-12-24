mod player;
mod song;

use vave_mod::Patch;
use vave_seq::{BlockOutput, Edit, History, Sequencer, Song, TRACKS};

/// What the sequencer needs to play a song.
#[derive(Clone, Debug)]
pub(crate) struct State {
    song: Song,
    history: History,
    pub(crate) patches: [Patch; TRACKS],
    pub(crate) sequencer: Sequencer,
    pub(crate) output: BlockOutput,
    block_count: u32,
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            song: Song::new(),
            history: History::new(),
            patches: [const { Patch::new() }; TRACKS],
            sequencer: Sequencer::new(),
            output: BlockOutput::new(),
            block_count: 0,
        }
    }

    /// Empties the state. A new one would take more than the stack of the device.
    pub(crate) fn reset(&mut self) {
        const SEQUENCER: Sequencer = Sequencer::new();
        const PATCH: Patch = Patch::new();
        self.reset_song();
        self.sequencer = SEQUENCER;
        self.block_count = 0;
        self.history.clear();
        self.patches.fill(PATCH);
    }

    fn reset_song(&mut self) {
        let _is_reset = self.song.apply(&Edit::Reset).is_ok();
    }
}

impl State {
    #[inline(never)]
    pub(crate) fn next_block(&mut self) {
        self.sequencer
            .next_block(&self.song, &self.patches, &mut self.output);
    }
}

pub(crate) fn run(state: &mut State, emit: &mut dyn FnMut(u32)) {
    state.reset();
    song::run(&mut state.song, &mut state.history, emit);
    state.reset_song();
    player::run(state, emit);
}
