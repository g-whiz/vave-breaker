//! The few functions that every shape on the display goes through.

pub use crate::shapes::{LARGE, SMALL};

/// The width of the display in pixels.
pub const WIDTH: usize = 240;
/// The number of rows that a [`Canvas`] holds.
pub const ROWS: usize = 8;

/// The pixels of a [`Canvas`], row by row, each as 5 bits of red, 6 of green, and 5
/// of blue.
pub type Pixels = [[u16; WIDTH]; ROWS];

/// The weight that covers a pixel fully.
const SOLID: u16 = 256;

/// A colour with 8 bits for each of red, green, and blue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colour {
    red: u8,
    green: u8,
    blue: u8,
}

impl Colour {
    /// Creates a colour.
    #[must_use]
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    /// Returns this colour with a part of another one, from 0 to 256 for all of it.
    #[must_use]
    pub const fn mixed(self, other: Self, part: u16) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a mean of two bytes is a byte"
        )]
        const fn mix(from: u8, to: u8, part: u16) -> u8 {
            let part = if part > SOLID { SOLID } else { part };
            let sum = from as u32 * (SOLID - part) as u32 + to as u32 * part as u32;
            (sum >> 8) as u8
        }
        Self {
            red: mix(self.red, other.red, part),
            green: mix(self.green, other.green, part),
            blue: mix(self.blue, other.blue, part),
        }
    }

    /// Returns 5 bits of red, 6 bits of green, and 5 bits of blue.
    const fn to_pixel(self) -> u16 {
        const fn nearest(channel: u8, steps: u16) -> u16 {
            (channel as u16 * steps + 127) / 255
        }
        nearest(self.red, 31) << 11 | nearest(self.green, 63) << 5 | nearest(self.blue, 31)
    }

    const fn from_pixel(pixel: u16) -> Self {
        let red = (pixel >> 11) as u8;
        let green = (pixel >> 5 & 0x3f) as u8;
        let blue = (pixel & 0x1f) as u8;
        Self {
            red: red << 3 | red >> 2,
            green: green << 2 | green >> 4,
            blue: blue << 3 | blue >> 2,
        }
    }
}

/// A rectangle, which may reach past the edges of the display.
#[expect(
    clippy::exhaustive_structs,
    reason = "a rectangle has no other properties"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// The column of the left edge.
    pub x: i16,
    /// The row of the upper edge.
    pub y: i16,
    /// The number of columns.
    pub width: i16,
    /// The number of rows.
    pub height: i16,
}

impl Area {
    /// Creates an area.
    #[must_use]
    pub const fn new(x: i16, y: i16, width: i16, height: i16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Returns the area without a border of this thickness.
    #[must_use]
    pub const fn inset(self, border: i16) -> Self {
        Self::new(
            self.x + border,
            self.y + border,
            self.width - 2 * border,
            self.height - 2 * border,
        )
    }

    /// Returns how much of a pixel lies inside the area with corners of this
    /// radius, from 0 to [`SOLID`].
    fn coverage(self, radius: i16, x: i16, y: i16) -> u16 {
        let (x, y) = (x - self.x, y - self.y);
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return 0;
        }
        let from_edge = |place: i16, size: i16| place.min(size - 1 - place);
        let (x, y) = (from_edge(x, self.width), from_edge(y, self.height));
        if x >= radius || y >= radius {
            return SOLID;
        }
        let distance = |place: i16| u32::from((2 * (radius - place) - 1).unsigned_abs()) * 128;
        let (x, y) = (distance(x), distance(y));
        let from_centre = x * x + y * y;
        let end = u32::from(radius.unsigned_abs()) * 256 + 128;
        let solid = end - u32::from(SOLID);
        if from_centre >= end * end {
            0
        } else if from_centre <= solid * solid {
            SOLID
        } else {
            let inside = end.saturating_sub(from_centre.isqrt());
            u16::try_from(inside).map_or(SOLID, |inside| inside.min(SOLID))
        }
    }
}

/// A shape with 4 bits of coverage for each pixel.
#[derive(Debug)]
pub struct Icon {
    x: i16,
    y: i16,
    width: usize,
    coverage: &'static [u8],
}

impl Icon {
    /// Creates an icon that is drawn `x` and `y` pixels away from its place.
    ///
    /// A byte holds two pixels, with the left one in the higher bits, and each row
    /// starts with a new byte.
    #[must_use]
    pub const fn new(x: i16, y: i16, width: usize, coverage: &'static [u8]) -> Self {
        Self {
            x,
            y,
            width,
            coverage,
        }
    }
}

/// A character of a [`Font`].
#[derive(Debug)]
pub struct Glyph {
    advance: i16,
    shape: Icon,
}

impl Glyph {
    /// Creates a character after which the next one follows `advance` pixels to the
    /// right. The place of `shape` is relative to the left edge and to the middle of
    /// the capitals.
    #[must_use]
    pub const fn new(advance: i16, shape: Icon) -> Self {
        Self { advance, shape }
    }
}

/// The characters of one size.
#[derive(Debug)]
pub struct Font {
    first: u8,
    glyphs: &'static [Glyph],
}

impl Font {
    /// Creates a font whose first character has the ASCII code `first`.
    #[must_use]
    pub const fn new(first: u8, glyphs: &'static [Glyph]) -> Self {
        Self { first, glyphs }
    }

    /// Returns the width of a text in pixels.
    #[must_use]
    pub fn width(&self, text: &str) -> i16 {
        self.glyphs_of(text).map(|glyph| glyph.advance).sum()
    }

    /// Returns the characters of a text without those that the font does not have.
    fn glyphs_of(&self, text: &str) -> impl Iterator<Item = &'static Glyph> {
        let (first, glyphs) = (self.first, self.glyphs);
        text.bytes()
            .filter_map(move |byte| glyphs.get(usize::from(byte.checked_sub(first)?)))
    }
}

/// Eight rows of the display. Each function draws the part of its shape that lies in
/// them.
#[derive(Debug)]
pub struct Canvas<'pixels> {
    pixels: &'pixels mut Pixels,
    top: i16,
}

impl<'pixels> Canvas<'pixels> {
    /// The number of rows, as a coordinate.
    pub const HEIGHT: i16 = 8;

    /// Creates a canvas whose first row is the row `top` of the display.
    #[must_use]
    pub const fn new(pixels: &'pixels mut Pixels, top: i16) -> Self {
        Self { pixels, top }
    }

    /// Returns whether any of `height` rows from `y` on lies on the canvas.
    #[must_use]
    pub const fn shows(&self, y: i16, height: i16) -> bool {
        y < self.top + Self::HEIGHT && y + height > self.top
    }

    /// Fills the whole canvas.
    pub fn clear(&mut self, colour: Colour) {
        *self.pixels = [[colour.to_pixel(); WIDTH]; ROWS];
    }

    /// Fills a rectangle with sharp corners.
    pub fn fill(&mut self, area: Area, colour: Colour) {
        let column = |x: i16| usize::try_from(x).unwrap_or(0).min(WIDTH);
        let columns = column(area.x)..column(area.x + area.width);
        let pixel = colour.to_pixel();
        let first = area.y - self.top;
        for (number, row) in (0..).zip(&mut *self.pixels) {
            if (first..first + area.height).contains(&number)
                && let Some(row) = row.get_mut(columns.clone())
            {
                row.fill(pixel);
            }
        }
    }

    /// Fills a rectangle whose corners have this radius.
    pub fn rounded(&mut self, area: Area, radius: i16, colour: Colour) {
        let radius = radius.min(area.width / 2).min(area.height / 2);
        for y in self.rows_of(area) {
            let from_edge = (y - area.y).min(area.y + area.height - 1 - y);
            let corner = if from_edge < radius { radius } else { 0 };
            self.fill(
                Area::new(area.x + corner, y, area.width - 2 * corner, 1),
                colour,
            );
            let right = area.x + area.width;
            for x in (area.x..area.x + corner).chain(right - corner..right) {
                self.blend(x, y, colour, area.coverage(radius, x, y));
            }
        }
    }

    /// Draws a border inside an area whose corners have this radius.
    pub fn frame(&mut self, area: Area, radius: i16, border: i16, colour: Colour) {
        self.border(area, radius, border, colour, |_, _| true);
    }

    /// Draws a part of a border, which starts at the top middle and goes clockwise.
    /// Its length is `part` of `whole`.
    pub fn frame_part(
        &mut self,
        area: Area,
        (radius, border): (i16, i16),
        colour: Colour,
        (part, whole): (u32, u32),
    ) {
        let Area { width, height, .. } = area;
        let around = 2 * (width + height);
        let drawn = u64::from(part) * u64::from(around.unsigned_abs());
        let drawn = drawn.checked_div(whole.into()).unwrap_or_default();
        let drawn = i16::try_from(drawn).map_or(around, |drawn| drawn.min(around));
        let half = width / 2;
        self.border(area, radius, border, colour, |x, y| {
            let (from_right, from_bottom) = (width - 1 - x, height - 1 - y);
            let nearest = x.min(from_right).min(y).min(from_bottom);
            let way = if y == nearest {
                (x - half).rem_euclid(around)
            } else if from_right == nearest {
                half + y
            } else if from_bottom == nearest {
                half + height + from_right
            } else {
                half + height + width + from_bottom
            };
            way < drawn
        });
    }

    /// Draws the pixels of a border for which `is_drawn` returns `true`. It gets
    /// their place inside the area.
    fn border(
        &mut self,
        area: Area,
        radius: i16,
        border: i16,
        colour: Colour,
        is_drawn: impl Fn(i16, i16) -> bool,
    ) {
        let (inner, inner_radius) = (area.inset(border), (radius - border).max(0));
        for y in self.rows_of(area) {
            let from_edge = (y - area.y).min(area.y + area.height - 1 - y);
            let is_line = from_edge < border;
            let corner = if from_edge < radius { radius } else { border };
            let corner = corner.max(border).min(area.width / 2);
            let straight = area.x + corner..area.x + area.width - corner;
            for x in area.x..area.x + area.width {
                let is_straight = straight.contains(&x);
                if is_straight && !is_line || !is_drawn(x - area.x, y - area.y) {
                    continue;
                }
                let weight = if is_straight || from_edge >= radius {
                    SOLID
                } else {
                    let outside = area.coverage(radius, x, y);
                    outside.saturating_sub(inner.coverage(inner_radius, x, y))
                };
                self.blend(x, y, colour, weight);
            }
        }
    }

    /// Fills a rectangle whose place and size are in sixteenths of a pixel. Pixels at
    /// its edges are covered partly.
    pub fn fine(&mut self, area: Area, colour: Colour) {
        let covered = |pixel: i16, start: i16, size: i16| {
            let (first, end) = (start.max(pixel * 16), (start + size).min(pixel * 16 + 16));
            (end - first).max(0).unsigned_abs()
        };
        let pixels = |start: i16, size: i16| {
            let end = start + size;
            start.div_euclid(16)..end.div_euclid(16) + i16::from(end.rem_euclid(16) > 0)
        };
        let columns = pixels(area.x, area.width);
        for y in pixels(area.y, area.height) {
            if !self.shows(y, 1) {
                continue;
            }
            let row = covered(y, area.y, area.height);
            for x in columns.clone() {
                self.blend(x, y, colour, row * covered(x, area.x, area.width));
            }
        }
    }

    /// Draws an icon.
    pub fn icon(&mut self, icon: &Icon, (x, y): (i16, i16), colour: Colour) {
        let (x, y) = (x + icon.x, y + icon.y);
        for (y, row) in (y..).zip(icon.coverage.chunks_exact(icon.width.div_ceil(2).max(1))) {
            if !self.shows(y, 1) {
                continue;
            }
            let weight = |steps: u8| u16::from(steps) * SOLID / 15;
            let weights = row
                .iter()
                .flat_map(|byte| [weight(byte >> 4), weight(byte & 15)]);
            for (x, weight) in (x..).zip(weights.take(icon.width)) {
                self.blend(x, y, colour, weight);
            }
        }
    }

    /// Writes a text from `x` on to the right. The row `y` is the middle of its
    /// capitals.
    pub fn text(&mut self, font: &Font, text: &str, (x, y): (i16, i16), colour: Colour) {
        let mut x = x;
        for glyph in font.glyphs_of(text) {
            self.icon(&glyph.shape, (x, y), colour);
            x += glyph.advance;
        }
    }

    fn rows_of(&self, area: Area) -> core::ops::Range<i16> {
        let first = area.y.max(self.top);
        let end = (area.y + area.height).min(self.top + Self::HEIGHT);
        first..end.max(first)
    }

    fn blend(&mut self, x: i16, y: i16, colour: Colour, weight: u16) {
        let (Ok(x), Ok(row)) = (usize::try_from(x), usize::try_from(y - self.top)) else {
            return;
        };
        let pixel = self.pixels.get_mut(row).and_then(|row| row.get_mut(x));
        if let Some(pixel) = pixel.filter(|_| weight > 0) {
            *pixel = if weight >= SOLID {
                colour.to_pixel()
            } else {
                let below = Colour::from_pixel(*pixel);
                below.mixed(colour, weight).to_pixel()
            };
        }
    }
}
