use vave_engine::synthesizer::Synthesizer;

use super::stage::{Stage, down, largest, plain};

#[test]
fn a_synthesizer_in_the_place_of_a_sounding_one_plays_like_a_new_one() {
    let [new, in_place] = [false, true].map(|is_in_place| {
        let mut stage = Stage::new(&plain());
        stage.press(&[down(0, 1, 48, 100), down(9, 2, 55, 100)]);
        stage.run(4000);
        let patch = stage.modulation.patch();
        if is_in_place {
            stage.synthesizer = Synthesizer::EMPTY;
            stage.synthesizer.follow(patch);
        } else {
            stage.synthesizer = Synthesizer::new(patch);
        }
        stage.audio = [Vec::new(), Vec::new()];
        stage.press(&[down(5000, 3, 60, 100)]);
        stage.run(8000);
        stage.audio
    });
    assert!(largest(&new[0]) > 0.1);
    assert_eq!(in_place, new);
}
