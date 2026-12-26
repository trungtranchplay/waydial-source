//! Smooth Vietnamese text from masks made by render-font.cs.
use crate::screen::{blend, Framebuffer, SIZE};
use embedded_graphics::pixelcolor::Rgb565;

const FONT: &[u8] = include_bytes!("../assets/font.dat");
const GLYPH: usize = 12;

#[derive(Clone, Copy, Debug)]
pub enum Face {
    /// The full Vietnamese alphabet.
    Small,
    Medium,
    /// Only digits, spaces, "," "-" "k" and "m".
    Large,
    Huge,
    /// Only digits and "-".
    Giant,
}

struct Glyph {
    width: usize,
    height: usize,
    left: i32,
    top: i32,
    advance: i32,
    cover: &'static [u8],
}

fn word(at: usize) -> usize {
    usize::from(u16::from_le_bytes([FONT[at], FONT[at + 1]]))
}

fn long(at: usize) -> usize {
    u32::from_le_bytes(FONT[at..at + 4].try_into().unwrap()) as usize
}

fn glyph(face: Face, c: char) -> Option<Glyph> {
    let head = 1 + face as usize * 8;
    let (count, table) = (word(head), long(head + 4));
    let code = u32::from(c) as usize;
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = (low + high) / 2;
        if word(table + middle * GLYPH) < code {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    let at = table + low * GLYPH;
    if low == count || word(at) != code {
        return None;
    }
    let (width, height) = (usize::from(FONT[at + 2]), usize::from(FONT[at + 3]));
    let pixels = long(at + 8);
    Some(Glyph {
        width,
        height,
        left: i32::from(FONT[at + 4] as i8),
        top: i32::from(FONT[at + 5]),
        advance: i32::from(FONT[at + 6]),
        cover: &FONT[pixels..pixels + width * height],
    })
}

pub fn width(face: Face, text: &str) -> i32 {
    text.chars().filter_map(|c| glyph(face, c)).map(|g| g.advance).sum()
}

/// The text itself, or its start and an ellipsis when it is wider than `room`.
pub fn fit(face: Face, text: &str, room: i32) -> String {
    if width(face, text) <= room {
        return text.into();
    }
    let mut short = String::new();
    let mut used = width(face, "…");
    for c in text.chars() {
        used += glyph(face, c).map_or(0, |g| g.advance);
        if used > room {
            break;
        }
        short.push(c);
    }
    short.truncate(short.trim_end().len());
    short + "…"
}

/// Draws from the left edge `x`, with the vertical middle of the digits and capitals at `y`.
pub fn draw(c: &mut Framebuffer, face: Face, text: &str, x: i32, y: i32, color: Rgb565) {
    let Some(tall) = glyph(face, '0') else { return };
    let top = y - tall.top - tall.height as i32 / 2;
    let mut pen = x;
    let size = i32::from(SIZE);
    for g in text.chars().filter_map(|c| glyph(face, c)) {
        for (row, line) in g.cover.chunks_exact(g.width.max(1)).enumerate() {
            for (col, &cover) in line.iter().enumerate() {
                let (px, py) = (pen + g.left + col as i32, top + g.top + row as i32);
                if cover == 0 || !(0..size).contains(&px) || !(0..size).contains(&py) {
                    continue;
                }
                let pixel = &mut c.pixels[(py * size + px) as usize];
                *pixel = blend(color, *pixel, u32::from(cover) + u32::from(cover >> 7));
            }
        }
        pen += g.advance;
    }
}

pub fn centered(c: &mut Framebuffer, face: Face, text: &str, x: i32, y: i32, color: Rgb565) {
    draw(c, face, text, x - width(face, text) / 2, y, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_every_letter_and_shortens_long_names() {
        for c in "Ngã tư Khuất Duy Tiến, đường Lê Văn Lương · Ủy ỡ ặ Ỹ…".chars() {
            assert!(glyph(Face::Small, c).is_some() && glyph(Face::Medium, c).is_some(), "{c}");
        }
        for (face, text) in [(Face::Large, "1,2 km"), (Face::Huge, "890 m"), (Face::Giant, "--0123456789")] {
            assert!(text.chars().all(|c| glyph(face, c).is_some()));
        }
        assert!(glyph(Face::Giant, 'x').is_none());
        let name = "Đường Hoàng Quốc Việt kéo dài";
        assert_eq!(fit(Face::Small, name, 400), name);
        let short = fit(Face::Small, name, 100);
        assert!(short.ends_with('…') && width(Face::Small, &short) <= 100 && short.len() > 10);
    }
}
