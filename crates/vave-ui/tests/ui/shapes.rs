use vave_ui::canvas::{Area, Canvas, Colour, LARGE, Pixels, ROWS, SMALL, WIDTH};

const BACK: Colour = Colour::new(0, 0, 0);
const FRONT: Colour = Colour::new(255, 255, 255);

/// Draws in strips that begin at `first`, and returns the rows 0 to 63.
fn drawn(first: i16, draw: impl Fn(&mut Canvas<'_>)) -> Vec<[u16; WIDTH]> {
    let mut rows = Vec::new();
    for top in (first..64).step_by(ROWS) {
        let mut pixels: Pixels = [[0; WIDTH]; ROWS];
        let mut canvas = Canvas::new(&mut pixels, top);
        canvas.clear(BACK);
        draw(&mut canvas);
        rows.extend(pixels);
    }
    rows.drain(..usize::try_from(-first).unwrap());
    rows.truncate(64);
    rows
}

fn all_shapes(canvas: &mut Canvas<'_>) {
    canvas.rounded(Area::new(3, 5, 41, 37), 9, FRONT);
    canvas.rounded(Area::new(50, 11, 7, 30), 20, FRONT);
    canvas.rounded(Area::new(-6, -4, 20, 20), 8, FRONT);
    canvas.frame(Area::new(60, 2, 50, 47), 10, 3, FRONT);
    canvas.frame_part(Area::new(120, 6, 53, 44), (7, 3), FRONT, (3, 5));
    canvas.fine(Area::new(16 * 180 + 5, 16 * 20 + 9, 16 * 9 + 3, 44), FRONT);
    canvas.text(&SMALL, "Ag#1", (200, 17), FRONT);
    canvas.text(&LARGE, "48", (200, 45), FRONT);
}

#[test]
fn a_shape_does_not_depend_on_where_the_strips_begin() {
    let whole = drawn(0, all_shapes);
    for first in -7..0 {
        assert!(drawn(first, all_shapes) == whole, "strips from row {first}");
    }
}

#[test]
fn a_rounded_shape_is_symmetric_and_fills_its_area() {
    let rows = drawn(0, |canvas| {
        canvas.rounded(Area::new(10, 4, 40, 30), 9, FRONT);
    });
    for y in 0..30 {
        for x in 0..40 {
            let pixel = rows[4 + y][10 + x];
            assert_eq!(pixel, rows[4 + y][49 - x]);
            assert_eq!(pixel, rows[33 - y][10 + x]);
            let is_in_cross = (9..31).contains(&x) || (9..21).contains(&y);
            assert!(!is_in_cross || pixel == 0xffff);
        }
    }
    assert_eq!(rows[4][10], 0);
    let edges = rows[5][10..20]
        .iter()
        .filter(|pixel| ![0, 0xffff].contains(*pixel));
    assert!(
        edges.count() > 0,
        "the edge has pixels that are partly covered"
    );
    assert!(rows[3].iter().chain(&rows[34]).all(|pixel| *pixel == 0));
}

#[test]
fn a_part_of_a_frame_grows_clockwise_from_the_top_middle() {
    let area = Area::new(10, 10, 40, 40);
    let part = |part| {
        drawn(0, |canvas| {
            canvas.frame_part(area, (6, 3), FRONT, (part, 80));
        })
    };
    let is_set = |rows: &[[u16; WIDTH]], x: usize, y: usize| rows[y][x] != 0;
    let quarter = part(20);
    assert!(is_set(&quarter, 31, 11) && is_set(&quarter, 48, 20));
    assert!(!is_set(&quarter, 48, 40) && !is_set(&quarter, 29, 11) && !is_set(&quarter, 11, 30));
    let most = part(75);
    assert!(is_set(&most, 48, 40) && is_set(&most, 30, 48) && is_set(&most, 11, 30));
    assert!(!is_set(&most, 28, 11));
    let whole = drawn(0, |canvas| canvas.frame(area, 6, 3, FRONT));
    assert_eq!(part(80), whole);
    assert!(part(0).iter().flatten().all(|pixel| *pixel == 0));
}

#[test]
fn a_part_of_a_frame_colours_only_the_corners_that_it_has_reached() {
    let area = Area::new(10, 10, 40, 40);
    for (part, reached) in [
        (4, [false; 4]),
        (20, [true, false, false, false]),
        (40, [true, true, false, false]),
        (60, [true, true, true, false]),
        (80, [true; 4]),
    ] {
        let rows = drawn(0, |canvas| {
            canvas.frame_part(area, (8, 2), FRONT, (part, 80));
        });
        let corners = [(40, 10), (40, 40), (10, 40), (10, 10)];
        let is_reached = corners.map(|(x, y)| {
            let rows = rows[y..y + 10].iter();
            rows.flat_map(|row| &row[x..x + 10])
                .any(|pixel| *pixel != 0)
        });
        assert_eq!(is_reached, reached, "{part} of 80");
    }
}
