//! Clock, weather and music: the views that need no route.
use crate::light;
use crate::scene::inflate;
use crate::screen::{blend, color, DisplayState, Framebuffer, SIZE};
use crate::settings::View;
use crate::text::{self, Face};
use embedded_graphics::{pixelcolor::{raw::RawU16, Rgb565}, prelude::RgbColor};
use miniz_oxide::inflate::core::DecompressorOxide;
use std::{f32::consts::TAU, sync::Arc};

const WHITE: Rgb565 = Rgb565::WHITE;
const MUTED: Rgb565 = color(0x9d14);
const DIM: Rgb565 = color(0x2967);
const PANEL: Rgb565 = color(0x18e5);
const RIM: Rgb565 = color(0x4a8b);
const CYAN: Rgb565 = color(0x367f);
const SUN: Rgb565 = color(0xfe07);
const CLOUD: Rgb565 = color(0xd6bb);
const SHADE: Rgb565 = color(0x8c93);
const RAIN: Rgb565 = color(0x4d9f);
const PINK: Rgb565 = color(0xfa8f);
const INK: Rgb565 = color(0x0862);
const MIDDLE: f32 = 119.5;

fn long(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

/// Fills where the distance is negative, with a smooth edge. Looks only within `reach` of the
/// middle, because the board pays for every pixel asked.
fn shape(c: &mut Framebuffer, (x, y): (f32, f32), reach: f32, ink: Rgb565, distance: impl Fn(f32, f32) -> f32) {
    let size = i32::from(SIZE);
    let span = |v: f32| ((v - reach - 1.0) as i32).clamp(0, size)..((v + reach + 2.0) as i32).clamp(0, size);
    for py in span(y) {
        for px in span(x) {
            let cover = (0.5 - distance(px as f32, py as f32)).clamp(0.0, 1.0);
            if cover > 0.0 {
                let pixel = &mut c.pixels[(py * size + px) as usize];
                *pixel = blend(ink, *pixel, (cover * 256.0) as u32);
            }
        }
    }
}

fn disc(c: &mut Framebuffer, x: f32, y: f32, r: f32, ink: Rgb565) {
    shape(c, (x, y), r, ink, |px, py| long(px - x, py - y) - r);
}

fn line(c: &mut Framebuffer, (ax, ay): (f32, f32), (bx, by): (f32, f32), width: f32, ink: Rgb565) {
    let (dx, dy) = (bx - ax, by - ay);
    let square = (dx * dx + dy * dy).max(0.001);
    let reach = dx.abs().max(dy.abs()) / 2.0 + width / 2.0;
    shape(c, ((ax + bx) / 2.0, (ay + by) / 2.0), reach, ink, |x, y| {
        let t = (((x - ax) * dx + (y - ay) * dy) / square).clamp(0.0, 1.0);
        long(x - ax - t * dx, y - ay - t * dy) - width / 2.0
    });
}

/// Part of a ring round the middle, clockwise from the top, with round ends.
fn arc(c: &mut Framebuffer, r: f32, width: f32, part: f32, ink: Rgb565) {
    let part = part.clamp(0.0, 1.0);
    let (ex, ey) = (part * TAU).sin_cos();
    let half = width / 2.0;
    let near = |d: f32| (r + d * (half + 1.0)).powi(2);
    let (inner, outer) = (near(-1.0), near(1.0));
    shape(c, (MIDDLE, MIDDLE), r + half, ink, |x, y| {
        let (dx, dy) = (x - MIDDLE, y - MIDDLE);
        let square = dx * dx + dy * dy;
        if !(inner..=outer).contains(&square) {
            return 1.0;
        }
        let (after, before) = (dx >= 0.0, dx * ey + dy * ex <= 0.0);
        if part >= 1.0 || if part <= 0.5 { after && before } else { after || before } {
            (square.sqrt() - r).abs() - half
        } else {
            long(dx, dy + r).min(long(dx - r * ex, dy + r * ey)) - half
        }
    });
}

fn triangle(c: &mut Framebuffer, points: [(f32, f32); 3], ink: Rgb565) {
    shape(c, points[1], 26.0, ink, |x, y| {
        (0..3).map(|i| {
            let ((ax, ay), (bx, by)) = (points[i], points[(i + 1) % 3]);
            ((bx - ax) * (ay - y) - (ax - x) * (by - ay)) / long(bx - ax, by - ay)
        }).fold(f32::MIN, f32::max) - 1.5
    });
}

/// A quiet night sky, tinted towards the top.
fn ground(c: &mut Framebuffer, top: Rgb565, bottom: Rgb565) {
    for (y, row) in c.pixels.chunks_exact_mut(usize::from(SIZE)).enumerate() {
        row.fill(blend(top, bottom, 256 - (y as u32 * 256 / 239)));
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Sky {
    Sun,
    Partly,
    #[default]
    Cloud,
    Rain,
    Storm,
    Fog,
    Night,
}

impl Sky {
    fn from_wire(value: u8) -> Self {
        use Sky::*;
        [Sun, Partly, Cloud, Rain, Storm, Fog, Night].get(usize::from(value)).copied().unwrap_or_default()
    }
}

fn cloud(c: &mut Framebuffer, x: f32, y: f32, s: f32, ink: Rgb565) {
    shape(c, (x, y - 2.0 * s), 23.0 * s, ink, |px, py| {
        let (px, py) = ((px - x) / s, (py - y) / s);
        let puff = |cx: f32, cy: f32, r: f32| long(px - cx, py - cy) - r;
        let base = long((px.abs() - 13.0).max(0.0), py - 6.0) - 8.0;
        base.min(puff(-6.0, -3.0, 9.5)).min(puff(6.0, -6.0, 12.0)) * s
    });
}

fn sun(c: &mut Framebuffer, x: f32, y: f32, s: f32) {
    for i in 0..8 {
        let (dy, dx) = (i as f32 * TAU / 8.0).sin_cos();
        line(c, (x + dx * 16.0 * s, y + dy * 16.0 * s), (x + dx * 21.0 * s, y + dy * 21.0 * s), 3.4 * s, SUN);
    }
    disc(c, x, y, 11.5 * s, SUN);
}

fn sky(c: &mut Framebuffer, kind: Sky, x: f32, y: f32, s: f32) {
    let drops = |c: &mut Framebuffer, xs: &[f32]| for &dx in xs {
        line(c, (x + (dx + 2.0) * s, y + 15.0 * s), (x + (dx - 1.5) * s, y + 23.0 * s), 2.8 * s, RAIN);
    };
    match kind {
        Sky::Sun => sun(c, x, y, s),
        Sky::Night => {
            shape(c, (x, y), 15.0 * s, color(0xff16), |px, py| {
                (long(px - x, py - y) - 15.0 * s).max(13.5 * s - long(px - x - 7.5 * s, py - y + 5.0 * s))
            });
        }
        Sky::Partly => {
            sun(c, x + 9.0 * s, y - 9.0 * s, s * 0.8);
            cloud(c, x - 3.0 * s, y + 5.0 * s, s * 0.9, CLOUD);
        }
        Sky::Cloud => {
            cloud(c, x + 8.0 * s, y - 6.0 * s, s * 0.7, SHADE);
            cloud(c, x - 2.0 * s, y + 2.0 * s, s * 0.95, CLOUD);
        }
        Sky::Rain => {
            cloud(c, x, y - 4.0 * s, s, CLOUD);
            drops(c, &[-11.0, 0.0, 11.0]);
        }
        Sky::Storm => {
            cloud(c, x, y - 4.0 * s, s, SHADE);
            drops(c, &[-12.0, 12.0]);
            line(c, (x + 2.0 * s, y + 9.0 * s), (x - 3.0 * s, y + 17.0 * s), 3.4 * s, SUN);
            line(c, (x - 3.0 * s, y + 17.0 * s), (x + 4.0 * s, y + 17.0 * s), 3.0 * s, SUN);
            line(c, (x + 4.0 * s, y + 17.0 * s), (x - 1.0 * s, y + 26.0 * s), 3.0 * s, SUN);
        }
        Sky::Fog => {
            cloud(c, x, y - 6.0 * s, s, CLOUD);
            for i in 0..2 {
                let dy = y + (13.0 + 7.0 * i as f32) * s;
                line(c, (x - 15.0 * s, dy), (x + 15.0 * s, dy), 2.8 * s, SHADE);
            }
        }
    }
}

fn degrees(c: &mut Framebuffer, face: Face, value: i32, x: i32, y: i32, r: f32, up: f32, ink: Rgb565) {
    let digits = value.to_string();
    let wide = text::width(face, &digits);
    text::draw(c, face, &digits, x - wide / 2, y, ink);
    let (cx, cy) = ((x - wide / 2 + wide) as f32 + r + 1.5, y as f32 - up);
    shape(c, (cx, cy), r * 1.3, ink, |px, py| (long(px - cx, py - cy) - r).abs() - r * 0.28);
}

/// Large digits, with the seconds round the rim.
fn digital(c: &mut Framebuffer, t: Time, weather: Option<&Weather>) {
    ground(c, color(0x0948), color(0x0842));
    for i in 0..60 {
        let (s, k) = (i as f32 * TAU / 60.0).sin_cos();
        let long = if i % 5 == 0 { 9.0 } else { 4.0 };
        let past = t.known && i <= t.second;
        let ink = if past { CYAN } else { color(0x39ea) };
        line(c, (MIDDLE + s * 115.0, MIDDLE - k * 115.0), (MIDDLE + s * (115.0 - long), MIDDLE - k * (115.0 - long)),
            if i % 5 == 0 { 3.0 } else { 1.8 }, ink);
    }
    digits(c, t, 112, WHITE, CYAN, MUTED);
    text::centered(c, if t.known { Face::Medium } else { Face::Small }, &t.date(), 120, 163, WHITE);
    if let Some(now) = weather {
        sky(c, now.sky, 101.0, 60.0, 0.72);
        degrees(c, Face::Medium, now.temperature.into(), 133, 60, 2.6, 4.0, WHITE);
    }
}

fn digits(c: &mut Framebuffer, t: Time, y: i32, left: Rgb565, right: Rgb565, dots: Rgb565) {
    let (hour, minute) = if t.known { (format!("{:02}", t.hour), format!("{:02}", t.minute)) } else { ("--".into(), "--".into()) };
    text::draw(c, Face::Giant, &hour, 111 - text::width(Face::Giant, &hour), y, left);
    text::draw(c, Face::Giant, &minute, 129, y, right);
    for dy in [-11, 11] {
        disc(c, MIDDLE, (y + dy) as f32, 3.8, dots);
    }
}

fn weather(c: &mut Framebuffer, w: &Weather) {
    let top = match w.sky {
        Sky::Sun | Sky::Partly => color(0x1b52),
        Sky::Night => color(0x0988),
        _ => color(0x2a4c),
    };
    ground(c, top, color(0x0864));
    text::centered(c, Face::Small, &text::fit(Face::Small, &w.place, 110), 120, 25, CLOUD);
    sky(c, w.sky, 66.0, 70.0, 1.2);
    degrees(c, Face::Giant, w.temperature.into(), 155, 68, 5.0, 17.0, WHITE);
    text::centered(c, Face::Medium, &text::fit(Face::Medium, &w.name, 200), 120, 113, WHITE);
    text::centered(c, Face::Small, &format!("{} - {} độ · Mưa {}%", w.low, w.high, w.rain), 120, 134, CLOUD);
    for pixel in &mut c.pixels[147 * usize::from(SIZE)..] {
        *pixel = blend(INK, *pixel, 115);
    }
    for (i, h) in w.hours.iter().enumerate() {
        let x = 68 + 52 * i as i32;
        text::centered(c, Face::Small, &format!("{}h", h.hour), x, 159, MUTED);
        sky(c, h.sky, x as f32, 180.0, 0.62);
        degrees(c, Face::Medium, h.temperature.into(), x - 2, 206, 2.4, 4.0, WHITE);
    }
}

fn music(c: &mut Framebuffer, song: &Song, position: u32) {
    ground(c, color(0x3148), color(0x0862));
    arc(c, 114.0, 5.0, 1.0, DIM);
    if song.duration > 0 {
        arc(c, 114.0, 5.0, position as f32 / song.duration as f32, PINK);
    }
    // Repeat: off, or this song again and again. Dim when the player cannot seek.
    let (fill, ink) = if song.repeat { (PINK, INK) } else { (PANEL, if song.seeks { WHITE } else { RIM }) };
    disc(c, MIDDLE, 45.0, 22.0, fill);
    shape(c, (MIDDLE, 45.0), 14.0, ink, |x, y| {
        let (dx, dy) = ((x - MIDDLE).abs(), (y - 45.0).abs());
        let (qx, qy) = (dx - 5.0, dy - 1.5);
        let track = (long(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - 6.0).abs() - 1.3;
        // Gaps in front of the arrow heads.
        let gap = |gx: f32, gy: f32| 4.6 - long(x - gx, y - gy);
        track.max(gap(127.5, 37.5)).max(gap(111.5, 52.5))
    });
    triangle(c, [(122.5, 33.5), (128.5, 37.5), (122.5, 41.5)], ink);
    triangle(c, [(116.5, 56.5), (110.5, 52.5), (116.5, 48.5)], ink);
    if song.repeat {
        disc(c, 136.0, 30.0, 8.5, WHITE);
        text::centered(c, Face::Small, "1", 136, 30, INK);
    }
    text::centered(c, Face::Medium, &text::fit(Face::Medium, &song.title, 186), 120, 84, WHITE);
    text::centered(c, Face::Small, &text::fit(Face::Small, &song.artist, 190), 120, 105, MUTED);
    // Buttons big enough for a glove.
    for x in [50.0, 189.0] { disc(c, x, 147.0, 25.0, PANEL); }
    disc(c, MIDDLE, 147.0, 32.0, WHITE);
    if song.playing {
        for x in [111.5, 127.5] { line(c, (x, 137.0), (x, 157.0), 6.5, INK); }
    } else {
        triangle(c, [(112.0, 134.0), (134.0, 147.0), (112.0, 160.0)], INK);
    }
    for (x, d) in [(50.0, -1.0), (189.0, 1.0)] {
        let p = [(x - 7.0 * d, 138.0), (x + 6.0 * d, 147.0), (x - 7.0 * d, 156.0)];
        triangle(c, if d > 0.0 { p } else { [p[2], p[1], p[0]] }, WHITE);
        line(c, (x + 9.0 * d, 139.0), (x + 9.0 * d, 155.0), 3.2, WHITE);
    }
    // Volume.
    for x in [66.0, 173.0] { disc(c, x, 198.0, 14.0, PANEL); line(c, (x - 5.0, 198.0), (x + 5.0, 198.0), 2.8, WHITE); }
    line(c, (173.0, 193.0), (173.0, 203.0), 2.8, WHITE);
    line(c, (89.0, 198.0), (150.0, 198.0), 5.0, DIM);
    line(c, (89.0, 198.0), (89.0 + 0.61 * f32::from(song.volume.min(100)), 198.0), 5.0, PINK);
}

/// Hands on dark enamel.
fn analog(c: &mut Framebuffer, t: Time) {
    ground(c, color(0x1082), color(0x0841));
    arc(c, 116.0, 3.2, 1.0, color(0x9a87));
    for i in 0..60 {
        let (s, k) = (i as f32 * TAU / 60.0).sin_cos();
        let at = |r: f32| (MIDDLE + s * r, MIDDLE - k * r);
        if i % 5 == 0 { line(c, at(107.0), at(91.0), 4.6, color(0xf6d3)); } else { line(c, at(108.0), at(104.0), 1.6, MUTED); }
    }
    if !t.known {
        text::centered(c, Face::Small, &t.date(), 120, 160, WHITE);
        return;
    }
    shape(c, (176.0, 120.0), 13.0, WHITE, |x, y| (x - 176.0).abs().max((y - 120.0).abs() * 1.3) - 13.0);
    text::centered(c, Face::Medium, &t.day.to_string(), 176, 120, INK);
    let hand = |c: &mut Framebuffer, turn: f32, reach: f32, back: f32, width: f32, ink: Rgb565| {
        let (s, k) = (turn * TAU).sin_cos();
        line(c, (MIDDLE - s * back, MIDDLE + k * back), (MIDDLE + s * reach, MIDDLE - k * reach), width, ink);
    };
    let minutes = t.minute as f32 + t.second as f32 / 60.0;
    hand(c, (t.hour as f32 + minutes / 60.0) / 12.0, 58.0, 12.0, 9.0, WHITE);
    hand(c, minutes / 60.0, 88.0, 14.0, 6.0, WHITE);
    hand(c, t.second as f32 / 60.0, 96.0, 20.0, 2.4, color(0xfb20));
    disc(c, MIDDLE, MIDDLE, 6.5, color(0xfb20));
    disc(c, MIDDLE, MIDDLE, 2.4, INK);
}

/// Three rings for hours, minutes and seconds.
fn rings(c: &mut Framebuffer, t: Time) {
    ground(c, color(0x0021), color(0x0021));
    for (r, part, ink, dim) in [
        (112.0, t.second as f32 / 60.0, color(0xfa8b), color(0x3083)),
        (98.0, t.minute as f32 / 60.0, color(0xafe6), color(0x1921)),
        (84.0, ((t.hour % 12) * 60 + t.minute) as f32 / 720.0, CYAN, color(0x0926)),
    ] {
        arc(c, r, 11.0, 1.0, dim);
        arc(c, r, 11.0, part, ink);
    }
    let time = if t.known { format!("{:02} {:02}", t.hour, t.minute) } else { "-- --".into() };
    text::centered(c, Face::Huge, &time, 120, 112, WHITE);
    for y in [107.0, 118.0] {
        disc(c, MIDDLE, y, 2.4, WHITE);
    }
    text::centered(c, Face::Small, &t.date(), 120, 143, MUTED);
}

/// The rider's own picture with the time on it.
fn photo(c: &mut Framebuffer, t: Time, picture: &Picture) {
    c.pixels.copy_from_slice(&picture.pixels);
    // Darker where the text stands, so it reads on any picture.
    for (y, row) in c.pixels.chunks_exact_mut(usize::from(SIZE)).enumerate() {
        let near = (74 - y as i32).abs().min((206 - y as i32).abs() * 2);
        let dark = (110 - near).clamp(0, 70) as u32;
        for pixel in row {
            *pixel = blend(Rgb565::BLACK, *pixel, dark);
        }
    }
    digits(c, t, 74, WHITE, WHITE, WHITE);
    text::centered(c, if t.known { Face::Medium } else { Face::Small }, &t.date(), 120, 206, WHITE);
}

fn nothing(c: &mut Framebuffer, title: &str, detail: &str) {
    ground(c, color(0x0948), color(0x0842));
    text::centered(c, Face::Medium, title, 120, 112, WHITE);
    text::centered(c, Face::Small, detail, 120, 138, MUTED);
}

/// The clock, the weather or the music, under any road sign that matters now.
pub fn paint(c: &mut Framebuffer, state: &DisplayState) {
    let data = &state.faces;
    match state.view {
        View::Weather => match &data.weather {
            Some(w) => weather(c, w),
            None => nothing(c, "Chưa có thời tiết", "Mở WayDial trên điện thoại"),
        },
        View::Music => match &data.song {
            Some(song) => music(c, song, data.position),
            None => nothing(c, "Chưa phát nhạc", "Bật nhạc trên điện thoại"),
        },
        _ => {
            let t = Time::new(data.now);
            match (data.dial, &data.picture) {
                (Dial::Analog, _) => analog(c, t),
                (Dial::Rings, _) => rings(c, t),
                (Dial::Photo, Some(picture)) => photo(c, t, picture),
                _ => digital(c, t, data.weather.as_deref()),
            }
        }
    }
    crate::views::warn_over(c, state);
}

/// The watch face shown in the clock view.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Dial {
    #[default]
    Digital,
    Analog,
    Rings,
    Photo,
}

impl Dial {
    pub fn from_wire(value: u8) -> Option<Self> {
        [Self::Digital, Self::Analog, Self::Rings, Self::Photo].get(usize::from(value)).copied()
    }
}

/// Local time taken apart. Unknown until the phone has told it after a power cut.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Time {
    known: bool,
    hour: u32,
    minute: u32,
    second: u32,
    day: u32,
    month: u32,
    weekday: usize,
}

impl Time {
    /// From seconds since 1970 on the rider's own clock.
    fn new(local: Option<u32>) -> Self {
        let Some(local) = local else { return Self::default() };
        let days = local / 86400;
        // Days counted from 1 March 2000, in years that end with February.
        let shifted = days - 11017;
        let year = (shifted * 4 + 3) / 1461;
        let of_year = shifted - year * 1461 / 4;
        let month = (of_year * 5 + 2) / 153;
        Self {
            known: true,
            hour: local / 3600 % 24,
            minute: local / 60 % 60,
            second: local % 60,
            day: of_year - (month * 153 + 2) / 5 + 1,
            month: (month + 2) % 12 + 1,
            weekday: (days as usize + 4) % 7,
        }
    }

    fn date(&self) -> String {
        const DAYS: [&str; 7] = ["Chủ Nhật", "Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy"];
        if self.known { format!("{}, {}/{}", DAYS[self.weekday], self.day, self.month) } else { "Mở WayDial để lấy giờ".into() }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Hour {
    hour: u8,
    sky: Sky,
    temperature: i8,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Weather {
    sky: Sky,
    temperature: i8,
    low: i8,
    high: i8,
    rain: u8,
    hours: [Hour; 3],
    place: String,
    name: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Song {
    pub playing: bool,
    repeat: bool,
    seeks: bool,
    volume: u8,
    /// Seconds.
    pub position: u32,
    pub duration: u32,
    title: String,
    artist: String,
}

/// The rider's picture. Compared by its number, not pixel by pixel.
#[derive(Clone, Debug)]
pub struct Picture {
    id: u32,
    pixels: Vec<Rgb565>,
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Picture {}

impl Picture {
    pub fn decode(id: u32, data: &[u8], decoder: &mut DecompressorOxide) -> Option<Self> {
        let mut bytes = vec![0; usize::from(SIZE).pow(2) * 2];
        inflate(decoder, data, &mut bytes).then(|| Self {
            id,
            pixels: bytes.chunks_exact(2).map(|b| RawU16::new(u16::from_le_bytes([b[0], b[1]])).into()).collect(),
        })
    }
}

/// Everything these views show, as it is this second.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Faces {
    pub dial: Dial,
    pub now: Option<u32>,
    pub weather: Option<Arc<Weather>>,
    pub song: Option<Arc<Song>>,
    pub position: u32,
    pub picture: Option<Arc<Picture>>,
}

/// One write from WayDial: a kind byte, then its fields.
#[derive(Debug, Eq, PartialEq)]
pub enum Message<'a> {
    /// Seconds since 1970 on the rider's own clock.
    Time(u32),
    Weather(Weather),
    Song(Option<Song>),
    Dial(Dial),
    /// Part of a zlib-packed RGB565 picture.
    Picture { index: u16, count: u16, data: &'a [u8] },
}

/// A length byte, then UTF-8.
fn string(data: &[u8]) -> Option<(String, &[u8])> {
    let (&size, rest) = data.split_first()?;
    let (text, rest) = rest.split_at_checked(size.into())?;
    Some((std::str::from_utf8(text).ok()?.into(), rest))
}

impl<'a> Message<'a> {
    pub fn decode(data: &'a [u8]) -> Option<Self> {
        let (&kind, data) = data.split_first()?;
        Some(match kind {
            1 => Self::Time(u32::from_le_bytes(data.try_into().ok()?)).filter_time()?,
            2 => {
                let (&[sky, temperature, low, high, rain], rest) = data.split_first_chunk()?;
                let (hours, rest) = rest.split_first_chunk::<9>()?;
                let (place, rest) = string(rest)?;
                let (name, _) = string(rest)?;
                let hour = |i: usize| Hour { hour: hours[i] % 24, sky: Sky::from_wire(hours[i + 1]), temperature: hours[i + 2] as i8 };
                Self::Weather(Weather {
                    sky: Sky::from_wire(sky),
                    temperature: temperature as i8,
                    low: low as i8,
                    high: high as i8,
                    rain: rain.min(100),
                    hours: [hour(0), hour(3), hour(6)],
                    place,
                    name,
                })
            }
            3 if data.is_empty() => Self::Song(None),
            3 => {
                let (&[flags, volume, a, b, c, d, e, f, g, h], rest) = data.split_first_chunk()?;
                let (title, rest) = string(rest)?;
                let (artist, _) = string(rest)?;
                Self::Song(Some(Song {
                    playing: flags & 1 != 0,
                    repeat: flags & 2 != 0,
                    seeks: flags & 4 != 0,
                    volume: volume.min(100),
                    position: u32::from_le_bytes([a, b, c, d]),
                    duration: u32::from_le_bytes([e, f, g, h]),
                    title,
                    artist,
                }))
            }
            4 => Self::Dial(Dial::from_wire(*data.first()?)?),
            5 => {
                let (&[a, b, c, d], data) = data.split_first_chunk()?;
                Self::Picture { index: u16::from_le_bytes([a, b]), count: u16::from_le_bytes([c, d]), data }
            }
            _ => return None,
        })
    }

    /// Nothing before 2020 can be right, and the calendar starts in 2000.
    fn filter_time(self) -> Option<Self> {
        (!matches!(self, Self::Time(..=1_577_836_800))).then_some(self)
    }
}

/// Room for a picture that zlib cannot shrink.
pub const PICTURE_LIMIT: usize = 120_000;

/// Joins the parts of a picture, which arrive in order.
#[derive(Default)]
pub struct Parts {
    next: u16,
    count: u16,
    bytes: Vec<u8>,
}

impl Parts {
    pub fn push(&mut self, index: u16, count: u16, data: &[u8]) -> Option<Vec<u8>> {
        if index == 0 {
            *self = Self { count, ..Self::default() };
        }
        if index != self.next || count != self.count || index >= count || self.bytes.len() + data.len() > PICTURE_LIMIT {
            *self = Self::default();
            return None;
        }
        self.bytes.extend_from_slice(data);
        self.next += 1;
        (self.next == count).then(|| std::mem::take(self).bytes)
    }
}

/// The brightness panel: the upper half is brighter, the lower half darker.
pub fn paint_light(c: &mut Framebuffer, level: u8) {
    let size = usize::from(SIZE);
    for (y, row) in c.pixels.chunks_exact_mut(size).enumerate() {
        row.fill(if (80..160).contains(&y) { Rgb565::BLACK } else { PANEL });
    }
    let (more, less) = (if level < light::LEVELS { WHITE } else { RIM }, if level > 1 { WHITE } else { RIM });
    line(c, (MIDDLE - 22.0, 43.0), (MIDDLE + 22.0, 43.0), 9.0, more);
    line(c, (MIDDLE, 21.0), (MIDDLE, 65.0), 9.0, more);
    line(c, (MIDDLE - 22.0, 197.0), (MIDDLE + 22.0, 197.0), 9.0, less);
    let digits = light::percent(level).to_string();
    let (wide, sign) = (text::width(Face::Huge, &digits), text::width(Face::Medium, "%"));
    let left = 120 - (50 + wide + 3 + sign) / 2;
    sun(c, left as f32 + 20.0, 111.0, 0.9);
    text::draw(c, Face::Huge, &digits, left + 50, 111, WHITE);
    text::draw(c, Face::Medium, "%", left + 53 + wide, 111, WHITE);
    for i in 0..light::LEVELS {
        let x = MIDDLE + (f32::from(i) - f32::from(light::LEVELS - 1) / 2.0) * 28.0;
        line(c, (x - 8.0, 145.0), (x + 8.0, 145.0), 8.0, if i < level { SUN } else { DIM });
    }
}

/// What a tap on the music view asks for, as sent to WayDial.
pub fn button(x: i32, y: i32) -> Option<u8> {
    // Middle, reach and code: back, play or pause, forward, quieter, louder, repeat.
    [(50, 147, 34, 1u8), (120, 147, 38, 2), (189, 147, 34, 3), (66, 198, 25, 4), (173, 198, 25, 5), (120, 45, 32, 6)]
        .into_iter()
        .map(|(bx, by, reach, code)| ((x - bx).pow(2) + (y - by).pow(2) - reach * reach, code))
        .min()
        .filter(|(past, _)| *past <= 0)
        .map(|(_, code)| code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlp::{Alert, Waze};
    use crate::navigation::{Navigation, LIMIT, SPEED};
    use miniz_oxide::deflate::compress_to_vec_zlib;

    const NOON: u32 = 1_798_122_942; // Thu 24 Dec 2026, 14:35:42 local.

    fn told(place: &str, name: &str, sky: u8, now: [i8; 3], hours: [u8; 9]) -> Weather {
        let mut wire = vec![2, sky, now[0] as u8, now[1] as u8, now[2] as u8, 70];
        wire.extend(hours);
        for text in [place, name] {
            wire.push(text.len() as u8);
            wire.extend(text.bytes());
        }
        let Some(Message::Weather(weather)) = Message::decode(&wire) else { panic!() };
        weather
    }

    fn song(flags: u8, title: &str) -> Song {
        let mut wire = vec![3, flags, 60, 90, 0, 0, 0, 240, 0, 0, 0];
        for text in [title, "Tên ca sĩ"] {
            wire.push(text.len() as u8);
            wire.extend(text.bytes());
        }
        let Some(Message::Song(Some(song))) = Message::decode(&wire) else { panic!() };
        song
    }

    #[test]
    fn tells_the_date() {
        for (local, date, time) in [
            (NOON, "Thứ Năm, 24/12", (14, 35, 42)),
            (1_709_164_800, "Thứ Năm, 29/2", (0, 0, 0)),
            (1_709_251_199, "Thứ Năm, 29/2", (23, 59, 59)),
            (1_709_251_200, "Thứ Sáu, 1/3", (0, 0, 0)),
            (1_767_225_600, "Thứ Năm, 1/1", (0, 0, 0)),
            (1_798_675_199, "Thứ Tư, 30/12", (23, 59, 59)),
        ] {
            let t = Time::new(Some(local));
            assert_eq!((t.date().as_str(), (t.hour, t.minute, t.second)), (date, time));
        }
        assert!(!Time::new(None).known);
    }

    #[test]
    fn reads_what_the_phone_sends() {
        assert_eq!(Message::decode(&[1, 0, 0, 0, 1]), None);
        assert_eq!(Message::decode(&[4, 2]), Some(Message::Dial(Dial::Rings)));
        assert_eq!(Message::decode(&[4, 9]), None);
        assert_eq!(Message::decode(&[3]), Some(Message::Song(None)));
        let weather = told("Hà Nội", "Mưa nhỏ", 3, [-2, -5, 21], [15, 3, 19, 18, 2, 18, 21, 6, 16]);
        assert_eq!((weather.temperature, weather.low, weather.hours[2].sky), (-2, -5, Sky::Night));
        let song = song(5, "Bài hát");
        assert!(song.playing && song.seeks && !song.repeat && song.position == 90 && song.duration == 240);
        // Cut short, or not text.
        for bad in [&[2, 1, 2, 3][..], &[3, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 5, 65], &[3, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 1, 255, 0], &[], &[9]] {
            assert_eq!(Message::decode(bad), None);
        }
    }

    #[test]
    fn joins_a_picture_in_order_only() {
        let packed = compress_to_vec_zlib(&[0x1f; 240 * 240 * 2], 6);
        let mut parts = Parts::default();
        let chunks: Vec<_> = packed.chunks(50).collect();
        let count = chunks.len() as u16;
        assert!(parts.push(1, count, chunks[0]).is_none());
        let mut whole = None;
        for (i, chunk) in chunks.iter().enumerate() {
            assert!(whole.is_none());
            whole = parts.push(i as u16, count, chunk);
        }
        let picture = Picture::decode(1, &whole.unwrap(), &mut Default::default()).unwrap();
        assert_eq!(picture.pixels.len(), 240 * 240);
        assert!(Picture::decode(1, &packed[..packed.len() - 1], &mut Default::default()).is_none());
        assert!(parts.push(0, 2, &[0; 60_001]).is_none() && parts.push(1, 2, &[0; 60_001]).is_none());
    }

    #[test]
    fn finds_the_button_under_a_finger() {
        let codes = [(50, 147), (125, 150), (189, 140), (60, 205), (180, 203), (120, 40), (120, 95), (120, 235)].map(|(x, y)| button(x, y));
        assert_eq!(codes, [Some(1), Some(2), Some(3), Some(4), Some(5), Some(6), None, None]);
    }

    #[test]
    fn the_brightness_panel_waits_for_pairing_and_updates() {
        let show = |state: DisplayState| {
            let mut c = Framebuffer::default();
            crate::screen::paint(&mut c, state, false, None);
            c
        };
        let open = |light| DisplayState { connected: true, light, lighting: true, ..Default::default() };
        let panels: Vec<_> = (1..=light::LEVELS).map(|level| show(open(level))).collect();
        assert!(panels.windows(2).all(|two| two[0].pixels != two[1].pixels));
        if let Ok(out) = std::env::var("WAYDIAL_PREVIEW") {
            for (i, panel) in panels.iter().enumerate() {
                crate::screen::write_ppm(panel, &format!("{out}/light-{}.ppm", i + 1));
            }
        }
        for passkey in [Some(123_456), None] {
            let update = if passkey.is_some() { crate::screen::Update::Idle } else { crate::screen::Update::Progress(40) };
            let busy = DisplayState { passkey, update, ..open(3) };
            assert!(show(busy.clone()).pixels == show(DisplayState { lighting: false, ..busy }).pixels);
        }
    }

    #[test]
    fn a_near_camera_covers_every_face() {
        let nav = Navigation { flags: SPEED | LIMIT, speed_tenths: 470, speed_limit: 50, ..Default::default() };
        let waze = |meters| Waze { alerts: vec![Alert { code: 2, meters: Some(meters), ..Default::default() }], ..Default::default() };
        let out = std::env::var("WAYDIAL_PREVIEW");
        let show = |name: &str, state: DisplayState| {
            let mut c = Framebuffer::default();
            crate::screen::paint(&mut c, state, false, None);
            if let Ok(out) = &out {
                crate::screen::write_ppm(&c, &format!("{out}/view-{name}.ppm"));
            }
            c.pixels
        };
        let mut land = vec![];
        for y in 0..240u16 {
            for x in 0..240u16 {
                land.extend((((x / 8) << 11) | ((y / 4) << 5) | (31 - y / 8)).to_le_bytes());
            }
        }
        let picture = Picture::decode(1, &compress_to_vec_zlib(&land, 6), &mut Default::default()).map(Arc::new);
        let data = Faces {
            now: Some(NOON),
            weather: Some(Arc::new(told("Hà Nội", "Mưa nhỏ", 3, [19, 16, 21], [15, 3, 19, 18, 2, 18, 21, 6, 16]))),
            song: Some(Arc::new(song(5, "Tên bài hát đang phát"))),
            position: 90,
            picture,
            ..Default::default()
        };
        let state = |view, faces: &Faces| DisplayState { connected: true, waydial: true, view, faces: faces.clone(), ..Default::default() };
        for (name, dial) in [("g-digital", Dial::Digital), ("g-analog", Dial::Analog), ("g-rings", Dial::Rings), ("g-photo", Dial::Photo)] {
            show(name, state(View::Clock, &Faces { dial, ..data.clone() }));
        }
        show("g-repeat", state(View::Music, &Faces { song: Some(Arc::new(song(7, "Một bài hát có cái tên rất là dài"))), ..data.clone() }));
        for (name, view) in [("g-clock", View::Clock), ("g-weather", View::Weather), ("g-music", View::Music)] {
            let plain = show(name, state(view, &data));
            show(&format!("{name}-none"), state(view, &Faces::default()));
            let with = |meters| DisplayState { navigation: Some(nav), waze: Some(Arc::new(waze(meters))), ..state(view, &data) };
            let far = show(&format!("{name}-far"), with(900));
            let near = show(&format!("{name}-near"), with(300));
            let changed = |other: &[Rgb565]| plain.iter().zip(other).filter(|(a, b)| a != b).count();
            assert!((300..6000).contains(&changed(&far)), "{}", changed(&far));
            assert!(changed(&near) > 40_000);
        }
    }
}
