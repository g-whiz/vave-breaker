use vave_seq::{SongTime, Swing, SwingGrid};

const GRIDS: [(SwingGrid, u16); 2] = [(SwingGrid::Eighth, 480), (SwingGrid::Sixteenth, 240)];

fn swings() -> impl Iterator<Item = (Swing, u16, u16)> {
    GRIDS.into_iter().flat_map(|(grid, pulses)| {
        (50..=75).map(move |share| (Swing::new(grid, share).unwrap(), pulses, u16::from(share)))
    })
}

fn time(pulses: u32) -> SongTime {
    SongTime::new(7, 0).unwrap().plus(pulses)
}

#[test]
fn the_middle_of_a_pair_moves_by_its_share() {
    for (swing, grid, share) in swings() {
        for pair in 0..480 / grid {
            let start = 2 * grid * pair;
            let middle = swing.apply(time(u32::from(start + grid)));
            let exact = f64::from(start) + f64::from(grid) * f64::from(share) / 50.0;
            let error = f64::from(middle.pulses_since(time(0))) - exact;
            assert!(error.abs() <= 0.5);
            assert_eq!(swing.apply(time(start.into())), time(start.into()));
        }
    }
}

#[test]
fn no_two_times_change_their_order() {
    for (swing, ..) in swings() {
        for pulse in 0..960 {
            let step = swing
                .apply(time(pulse + 1))
                .pulses_since(swing.apply(time(pulse)));
            assert!((0..=2).contains(&step));
        }
    }
}

#[test]
fn removing_swing_finds_the_earliest_time() {
    for (swing, ..) in swings() {
        for pulse in 0..960 {
            let earliest = (0..=960).find(|earlier| {
                let moved = swing.apply(time(*earlier));
                moved.pulses_since(time(pulse)) >= 0
            });
            assert_eq!(swing.remove(time(pulse)), time(earliest.unwrap()));
        }
    }
}

#[test]
fn pairs_go_on_before_the_start_of_the_song() {
    for (swing, ..) in swings() {
        for pulse in 0..960 {
            let before = SongTime::START.minus(960).plus(pulse);
            assert_eq!(
                swing.apply(before).plus(960),
                swing.apply(SongTime::START.plus(pulse))
            );
        }
    }
}

#[test]
fn an_even_share_changes_nothing() {
    for (grid, _) in GRIDS {
        let swing = Swing::new(grid, 50).unwrap();
        for pulse in 0..960 {
            assert_eq!(swing.apply(time(pulse)), time(pulse));
            assert_eq!(swing.remove(time(pulse)), time(pulse));
        }
        assert!(Swing::new(grid, 49).is_err());
        assert!(Swing::new(grid, 76).is_err());
    }
}

#[test]
fn a_swing_returns_the_grid_and_the_share_that_made_it() {
    for grid in [SwingGrid::Eighth, SwingGrid::Sixteenth] {
        for share in 50..=75 {
            let swing = Swing::new(grid, share).unwrap();
            assert_eq!((swing.grid(), swing.share()), (grid, share));
        }
    }
    assert_eq!(Swing::STRAIGHT.share(), 50);
}
