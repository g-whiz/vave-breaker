use vave_engine::{
    DRUM_TRACKS, InstrumentLimit, KIT, SAMPLER, SAMPLER_TRACKS, SYNTHESIZER, check_instruments,
};
use vave_seq::TRACKS;

#[test]
fn only_so_many_tracks_play_breaks_or_drums() {
    let kinds = [
        None,
        Some(SAMPLER.kind()),
        Some(KIT.kind()),
        Some(SYNTHESIZER.kind()),
    ];
    let choices = kinds.len();
    for number in 0..choices.pow(u32::try_from(TRACKS).unwrap()) {
        let mut rest = number;
        let tracks: [usize; TRACKS] = core::array::from_fn(|_| {
            let choice = rest % choices;
            rest /= choices;
            choice
        });
        let count = |wanted: usize| tracks.iter().filter(|choice| **choice == wanted).count();
        let expected = if count(1) > SAMPLER_TRACKS {
            Err(InstrumentLimit::Samplers)
        } else if count(2) > DRUM_TRACKS {
            Err(InstrumentLimit::Drums)
        } else {
            Ok(())
        };
        let result = check_instruments(tracks.map(|choice| kinds[choice]));
        assert_eq!(result, expected, "{tracks:?}");
    }
}
