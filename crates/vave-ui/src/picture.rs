use crate::canvas::{Canvas, Pixels, ROWS, WIDTH};

/// The width and the height of the display in pixels.
pub const SIZE: u16 = 240;

const STRIPS: usize = WIDTH / ROWS;
const TILE_WIDTH: usize = 30;
const TILES: usize = WIDTH / TILE_WIDTH;

/// A rectangle of the display with its new pixels.
#[derive(Clone, Copy, Debug)]
pub struct Region<'pixels> {
    x: u16,
    y: u16,
    width: u16,
    bytes: &'pixels [u8],
}

impl<'pixels> Region<'pixels> {
    /// Returns the column of the left edge.
    #[must_use]
    pub const fn x(&self) -> u16 {
        self.x
    }

    /// Returns the row of the upper edge.
    #[must_use]
    pub const fn y(&self) -> u16 {
        self.y
    }

    /// Returns the width in pixels.
    #[must_use]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Returns the pixels, [`ROWS`] rows from the left to the right, as 5 bits of red, 6 of green,
    /// and 5 of blue, with the higher byte first.
    #[must_use]
    pub const fn bytes(&self) -> &'pixels [u8] {
        self.bytes
    }
}

/// Draws the display in strips of 8 rows, and finds what changed.
///
/// It keeps a checksum of each tile of 30 x 8 pixels instead of the picture. Two
/// different tiles have the same checksum with a chance of about 1 in 4 billion,
/// and then the old one stays until it changes again.
#[derive(Clone, Debug)]
pub struct Picture {
    pixels: Pixels,
    bytes: [u8; WIDTH * ROWS * 2],
    checksums: [[Option<u32>; TILES]; STRIPS],
    next: usize,
}

impl Default for Picture {
    fn default() -> Self {
        Self::new()
    }
}

impl Picture {
    /// The number of strips from the top of the display to the bottom.
    pub const STRIPS: usize = STRIPS;

    /// Creates a picture for a display that shows something unknown.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            pixels: [[0; WIDTH]; ROWS],
            bytes: [0; WIDTH * ROWS * 2],
            checksums: [[None; TILES]; STRIPS],
            next: 0,
        }
    }

    /// Sends the whole display again in the next round, for example after a transfer
    /// to the display failed.
    pub fn forget(&mut self) {
        self.checksums = [[None; TILES]; STRIPS];
    }

    /// Lets `draw` fill the next strip, and passes each region that changed to
    /// `show`. After the last strip, it returns `true` and goes on at the top.
    ///
    /// The canvas still holds an earlier strip, so `draw` has to clear it first.
    pub fn draw_next(
        &mut self,
        draw: impl FnOnce(&mut Canvas<'_>),
        mut show: impl FnMut(Region<'_>),
    ) -> bool {
        let strip = self.next;
        self.next = (strip + 1) % STRIPS;
        let coordinate = |pixels: usize| u16::try_from(pixels).unwrap_or(SIZE);
        let top = coordinate(strip * ROWS);
        draw(&mut Canvas::new(&mut self.pixels, top.cast_signed()));

        let mut is_changed = [false; TILES];
        let Some(checksums) = self.checksums.get_mut(strip) else {
            return true;
        };
        for (tile, (old, is_changed)) in checksums.iter_mut().zip(&mut is_changed).enumerate() {
            let new = Some(checksum(&self.pixels, tile));
            *is_changed = *old != new;
            *old = new;
        }
        let mut first = 0;
        for run in is_changed.chunk_by(|left, right| left == right) {
            if run.first() == Some(&true) {
                let columns = first * TILE_WIDTH..(first + run.len()) * TILE_WIDTH;
                show(Region {
                    x: coordinate(columns.start),
                    y: top,
                    width: coordinate(columns.len()),
                    bytes: copy(&self.pixels, columns, &mut self.bytes),
                });
            }
            first += run.len();
        }
        self.next == 0
    }
}

fn checksum(pixels: &Pixels, tile: usize) -> u32 {
    let columns = tile * TILE_WIDTH..(tile + 1) * TILE_WIDTH;
    let row_parts = pixels.iter().filter_map(|row| row.get(columns.clone()));
    row_parts.flatten().fold(0x811c_9dc5, |sum: u32, pixel| {
        (sum.rotate_left(5) ^ u32::from(*pixel)).wrapping_mul(0x9e37_79b1)
    })
}

fn copy<'bytes>(
    pixels: &Pixels,
    columns: core::ops::Range<usize>,
    bytes: &'bytes mut [u8; WIDTH * ROWS * 2],
) -> &'bytes [u8] {
    let count = columns.len() * ROWS * 2;
    let row_parts = pixels.iter().filter_map(|row| row.get(columns.clone()));
    for (pixel, place) in row_parts.flatten().zip(bytes.as_chunks_mut().0) {
        *place = pixel.to_be_bytes();
    }
    bytes.get(..count).unwrap_or_default()
}
