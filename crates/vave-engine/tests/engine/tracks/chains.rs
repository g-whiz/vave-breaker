use vave_dsp::TICK_FRAMES;
use vave_engine::{
    KIT, Recording, SAMPLER, SYNTHESIZER, TickBuffer, Track, TrackAudio, TrackReport,
    channel::Channel, chops::Chops, context::TickContext, kit::Kit, sampler::Sampler,
    slot::InsertSlot, synthesizer::Synthesizer,
};
use vave_mod::{InsertIndex, ModuleDescriptor, Norm, Patch, Place, SlotIndex, TrackModulation};
use vave_seq::{
    ClipIndex, Command, Event, Launch, NoteEnd, NoteStart, TRACKS, TickIndex, TrackIndex,
};

use crate::song::{Material, Stage, bits, random_song, track};

enum Instrument {
    Sampler(Box<Sampler>),
    Kit(Box<Kit>),
    Synthesizer(Box<Synthesizer>),
}

/// The parts of a track, which the test joins by itself.
struct Parts {
    modulation: Box<TrackModulation>,
    instrument: Instrument,
    slots: Vec<InsertSlot>,
    channel: Channel,
    report: TrackReport,
    /// The first tempo that the test measures, because that of the songs is steady.
    tempo: Option<f32>,
}

impl Parts {
    fn new(patch: &Patch, chops: &Chops) -> Self {
        let mut modulation = Box::new(TrackModulation::new());
        modulation.load(patch);
        let kind = patch.module(Place::Instrument).map(ModuleDescriptor::kind);
        let instrument = if kind == Some(SAMPLER.kind()) {
            let mut sampler = Sampler::new(patch);
            *sampler.chops_mut() = chops.clone();
            Instrument::Sampler(Box::new(sampler))
        } else if kind == Some(KIT.kind()) {
            Instrument::Kit(Box::new(Kit::new()))
        } else {
            assert_eq!(kind, Some(SYNTHESIZER.kind()));
            Instrument::Synthesizer(Box::new(Synthesizer::new(patch)))
        };
        Self {
            modulation,
            instrument,
            slots: InsertIndex::all().map(InsertSlot::new).collect(),
            channel: Channel::new(patch),
            report: TrackReport::new(),
            tempo: None,
        }
    }

    fn start(&mut self, start: NoteStart, recordings: &[Recording<'_>]) {
        let modulation = &mut self.modulation;
        match &mut self.instrument {
            Instrument::Sampler(sampler) => sampler.note_on(start, recordings, modulation),
            Instrument::Kit(kit) => kit.note_on(start, modulation),
            Instrument::Synthesizer(synthesizer) => synthesizer.note_on(start, modulation),
        };
    }

    fn end(&mut self, end: NoteEnd) {
        let modulation = &mut self.modulation;
        match &mut self.instrument {
            Instrument::Sampler(sampler) => sampler.note_off(end, modulation),
            Instrument::Kit(kit) => kit.note_off(end, modulation),
            Instrument::Synthesizer(synthesizer) => synthesizer.note_off(end, modulation),
        }
    }

    fn render(&mut self, stage: &Stage<'_>, number: usize) -> TrackAudio {
        let mut audio = TrackAudio::SILENT;
        let tempo = *self.tempo.get_or_insert_with(|| tempo(stage));
        for (tick, mut audio) in audio.ticks_mut() {
            for event in stage.events.events(track(number), tick) {
                match event {
                    Event::NoteStart(start) => self.start(start, stage.recordings()),
                    Event::NoteEnd(end) => self.end(end),
                    Event::Patch(change) => self.modulation.apply(&change).unwrap(),
                    Event::Jump(position) => self.modulation.set_position(position),
                    Event::ClipStart(start) => self.modulation.start_clip(start.origin()),
                    Event::Segment(lane, segment) => self.modulation.set_segment(lane, segment),
                }
            }
            self.modulation.tick(stage.events.position(tick));
            let context = TickContext::new(&self.modulation, stage.recordings(), tempo)
                .with_loops(stage.loops());
            let [left, right] = audio.channels();
            render_tick(
                &mut self.instrument,
                &context,
                &mut self.report,
                left,
                right,
            );
            for slot in &mut self.slots {
                slot.process(&context, &mut self.report, left, right);
            }
            self.channel.process(&self.modulation, &mut audio);
            let modulation = &mut self.modulation;
            match &mut self.instrument {
                Instrument::Sampler(sampler) => sampler.finish_tick(modulation),
                Instrument::Kit(kit) => kit.finish_tick(modulation),
                Instrument::Synthesizer(synthesizer) => synthesizer.finish_tick(modulation),
            }
        }
        audio
    }
}

fn render_tick(
    instrument: &mut Instrument,
    context: &TickContext<'_>,
    report: &mut TrackReport,
    left: &mut TickBuffer,
    right: &mut TickBuffer,
) {
    match instrument {
        Instrument::Sampler(sampler) => sampler.render(context, report, left, right),
        Instrument::Kit(kit) => kit.render(context, report, left, right),
        Instrument::Synthesizer(synthesizer) => synthesizer.render(context, report, left, right),
    }
}

/// Returns the tempo of a block whose position moves.
fn tempo(stage: &Stage<'_>) -> f32 {
    let mut ticks = TickIndex::all().map(|tick| stage.events.position(tick).fraction());
    let first = ticks.next().unwrap();
    let last = ticks.last().unwrap();
    let frames = f32::from(128 - TICK_FRAMES);
    #[expect(
        clippy::cast_precision_loss,
        reason = "the engine rounds in the same way"
    )]
    let moved = last.wrapping_sub(first) as f32;
    moved * (1.0 / (4_294_967_296.0 * frames))
}

/// Lets an LFO and the steps restart with a clip, and the random values never.
fn follow_the_clips(stage: &mut Stage<'_>) {
    for track in 0..TRACKS {
        for (slot, number, restart) in [(0, 6, 1), (2, 4, 1), (3, 4, 2)] {
            let slot = Place::Slot(SlotIndex::new(slot).unwrap());
            stage.set(track, slot, number, Norm::for_choice(restart, 3));
        }
    }
}

#[test]
fn a_track_plays_its_parts_in_their_order() {
    let mut material = Material::new();
    let material = material.lend();
    for seed in 1..=6 {
        let mut stage = random_song(&material, seed);
        follow_the_clips(&mut stage);
        let mut tracks = [const { None::<Box<Track>> }; TRACKS].map(|_| Box::new(Track::new()));
        let mut parts: Vec<_> = (0..TRACKS)
            .map(|number| Parts::new(&stage.patches[number], &stage.chops[number]))
            .collect();
        let mut loudest = [0.0_f32; TRACKS];
        for block in 0..1500 {
            if block == 300 {
                let launch = Launch::Start(ClipIndex::new(1).unwrap());
                for track in TrackIndex::all() {
                    stage.sequencer.command(Command::Launch(track, launch));
                }
            }
            if block == 1100 {
                stage.sequencer.command(Command::Start);
            }
            stage.next_block();
            for number in 0..TRACKS {
                tracks[number].render(&stage.input(number));
                let expected = parts[number].render(&stage, number);
                let audio = tracks[number].audio();
                for (sound, expected) in audio.channels().into_iter().zip(expected.channels()) {
                    assert!(
                        bits(sound) == bits(expected),
                        "track {number} in block {block} with the seed {seed}"
                    );
                }
                if block % 50 == 0 {
                    let text = |audio: &TrackAudio| format!("{audio:?}");
                    assert!(text(audio) == text(&expected), "sends of track {number}");
                }
                let peaks = tracks[number].report().peaks();
                loudest[number] = loudest[number].max(peaks[0]).max(peaks[1]);
            }
            stage.finish_block();
        }
        assert!(loudest.iter().all(|peak| *peak > 0.001), "{loudest:?}");
    }
}
