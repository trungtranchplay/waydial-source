use crate::faces::{self, Faces};
use crate::hlp::Waze;
use crate::map::MapTexture;
use crate::scene::Vehicle;
use crate::settings::View;
use crate::views;
use crate::navigation::{
    Maneuver, Navigation, RouteShape, CAMERA, DEMO, FROM_PHONE, GUIDANCE, HAZARD, LIMIT,
    SPEED, WARNING,
};
use embedded_graphics::{
    geometry::{OriginDimensions, Point, Size},
    mono_font::{
        ascii::{FONT_10X20, FONT_6X9, FONT_8X13_BOLD},
        MonoTextStyle,
    },
    pixelcolor::Rgb565,
    prelude::*,
    primitives::{Circle, Line, PrimitiveStyle, Rectangle, RoundedRectangle},
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};
use std::{convert::Infallible, sync::Arc};

pub const SIZE: u16 = 240;
const CENTER: i32 = 120;
const BG: Rgb565 = color(0x0883);
const PANEL: Rgb565 = color(0x1328);
const MINT: Rgb565 = color(0x7f97);
const WHITE: Rgb565 = color(0xf79e);
const MUTED: Rgb565 = color(0xa5f9);
const ORANGE: Rgb565 = color(0xfd50);
const WARNING_BG: Rgb565 = color(0x5945);
const SIGN_WHITE: Rgb565 = color(0xffff);
/// Route closer than this behind the rider is cut off.
pub(crate) const BEHIND: f32 = -30.0;

pub(crate) const fn color(value: u16) -> Rgb565 {
    Rgb565::new(
        (value >> 11) as u8,
        ((value >> 5) & 63) as u8,
        (value & 31) as u8,
    )
}

pub struct Framebuffer {
    pub pixels: Vec<Rgb565>,
}

impl Default for Framebuffer {
    fn default() -> Self {
        Self {
            pixels: vec![BG; usize::from(SIZE).pow(2)],
        }
    }
}

impl Framebuffer {
    /// One row of the picture, or nothing outside it.
    pub fn row_mut(&mut self, y: i32) -> Option<&mut [Rgb565]> {
        let width = usize::from(SIZE);
        self.pixels.chunks_exact_mut(width).nth(usize::try_from(y).ok()?)
    }
}

impl OriginDimensions for Framebuffer {
    fn size(&self) -> Size {
        Size::new(u32::from(SIZE), u32::from(SIZE))
    }
}

impl DrawTarget for Framebuffer {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I: IntoIterator<Item = Pixel<Rgb565>>>(
        &mut self,
        pixels: I,
    ) -> Result<(), Self::Error> {
        let width = usize::from(SIZE);
        for Pixel(point, color) in pixels {
            if (0..i32::from(SIZE)).contains(&point.x) && (0..i32::from(SIZE)).contains(&point.y) {
                self.pixels[point.y as usize * width + point.x as usize] = color;
            }
        }
        Ok(())
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Rgb565) -> Result<(), Self::Error> {
        let clipped = area.intersection(&self.bounding_box());
        if clipped.size.width != 0 {
            let width = usize::from(SIZE);
            let x = clipped.top_left.x as usize;
            let y = clipped.top_left.y as usize;
            for row in y..y + clipped.size.height as usize {
                let start = row * width + x;
                self.pixels[start..start + clipped.size.width as usize].fill(color);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Update {
    #[default]
    Idle,
    Progress(u8),
    Restarting,
    Failed,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DisplayState {
    pub connected: bool,
    /// WayDial on the phone is sending. Without it there is no map, whatever Waze Mod does.
    pub waydial: bool,
    pub navigation: Option<Navigation>,
    /// WayDial's own packet while Waze Mod leads: its road signs join Waze's.
    pub own: Option<Navigation>,
    /// Fresh Waze Mod details: streets, lanes, arrival, every alert ahead.
    pub waze: Option<Arc<Waze>>,
    pub passkey: Option<u32>,
    pub update: Update,
    pub view: View,
    /// Drawn in the 3D view.
    pub vehicle: Vehicle,
    /// For the clock, weather and music views.
    pub faces: Faces,
    /// The view has just been changed: name it for a moment.
    pub picked: bool,
    /// Brightness level of the backlight, and whether its panel is open.
    pub light: u8,
    pub lighting: bool,
    /// Metres ridden since the last packet at its speed, in decimetres, so the map scrolls
    /// smoothly between packets instead of jumping about once a second.
    pub travelled_dm: u16,
}

pub fn paint(
    canvas: &mut Framebuffer,
    state: DisplayState,
    map: Option<&MapTexture>,
) {
    let free = state.update == Update::Idle && state.passkey.is_none();
    if state.lighting && free {
        faces::paint_light(canvas, state.light);
        return;
    }
    let picked = (state.picked && free).then_some(state.view);
    paint_state(canvas, state, map);
    if let Some(view) = picked {
        views::paint_name(canvas, view);
    }
}

fn paint_state(
    canvas: &mut Framebuffer,
    state: DisplayState,
    map: Option<&MapTexture>,
) {
    let nav = state.navigation.unwrap_or_default();
    let demo = nav.has(DEMO);
    let phone = nav.has(FROM_PHONE);
    canvas.pixels.fill(BG);
    ring(canvas, CENTER, 120, 117, PANEL);
    let brand = if phone {
        "WAYDIAL"
    } else if demo {
        "WAYDIAL  DEMO"
    } else {
        "WAYDIAL"
    };
    label(canvas, brand, CENTER, 23, 1, WHITE);
    match state.update {
        Update::Idle => {}
        update => {
            label(canvas, "CAP NHAT", CENTER, 76, 2, MINT);
            match update {
                Update::Failed => label(canvas, "CHUA HOAN TAT", CENTER, 112, 2, ORANGE),
                Update::Restarting => label(canvas, "KHOI DONG LAI", CENTER, 112, 2, WHITE),
                Update::Progress(percent) => {
                    label(canvas, &format!("{percent}%"), CENTER, 108, 3, WHITE);
                    rounded(canvas, (45, 156, 150, 13), PANEL);
                    if percent > 0 {
                        rounded(canvas, (47, 158, 146 * u32::from(percent) / 100, 9), MINT);
                    }
                }
                Update::Idle => unreachable!(),
            }
            return;
        }
    }
    if let Some(passkey) = state.passkey {
        label(canvas, "MA GHEP NOI", CENTER, 76, 2, MINT);
        label(canvas, &format!("{passkey:06}"), CENTER, 109, 3, WHITE);
        label(canvas, "NHAP TREN DIEN THOAI", CENTER, 168, 1, MUTED);
        return;
    }
    if matches!(state.view, View::Clock | View::Weather | View::Music) {
        faces::paint(canvas, &state);
        return;
    }
    if state.view == View::Bike && views::road::shows(&state) {
        views::road::paint(canvas, &state, map);
        return;
    }
    if state.view != View::Bike {
        match state.navigation {
            None => views::paint_waiting(canvas, state.connected),
            Some(nav) if state.view == View::Map => views::paint_map(canvas, &state, nav, map),
            Some(nav) => views::paint_turn(canvas, &state, nav),
        }
        return;
    }
    // The 3D view with nothing to show on the road.
    if nav.has(GUIDANCE) {
        dot(canvas, CENTER, 79, 35, PANEL);
        path(canvas, 103, 80, 115, 91, MINT, 6);
        path(canvas, 115, 91, 139, 66, MINT, 6);
        label(canvas, nav.maneuver.label(), CENTER, 127, 2, WHITE);
    } else {
        let title = if state.connected {
            "CHO CHI DAN"
        } else {
            "CHO KET NOI"
        };
        label(canvas, title, CENTER, 101, 2, MINT);
        if !nav.has(SPEED) {
            let subtitle = if state.connected {
                "BLUETOOTH DA KET NOI"
            } else {
                "WAZE HUD / WAYDIAL"
            };
            label(canvas, subtitle, CENTER, 135, 1, MUTED);
        }
    }
    if nav.has(SPEED) {
        let sx = 65;
        rounded(canvas, (sx - 28, 195, 56, 15), BG);
        label(
            canvas,
            &format!("{} km/h", (nav.speed_tenths + 5) / 10),
            sx,
            198,
            1,
            WHITE,
        );
    }
    if nav.has(WARNING) {
        let wx = 173;
        rounded(canvas, (wx - 32, 195, 64, 15), WARNING_BG);
        label(
            canvas,
            &format!("VUOT +{}", nav.excess),
            wx,
            198,
            1,
            ORANGE,
        );
    }
    draw_road_signs(canvas, nav);
}

fn label(c: &mut Framebuffer, text: &str, x: i32, y: i32, scale: u8, color: Rgb565) {
    let font = match scale {
        1 => &FONT_6X9,
        2 => &FONT_8X13_BOLD,
        _ => &FONT_10X20,
    };
    let style = TextStyleBuilder::new()
        .baseline(Baseline::Top)
        .alignment(Alignment::Center)
        .build();
    let _ = Text::with_text_style(
        text,
        Point::new(x, y),
        MonoTextStyle::new(font, color),
        style,
    )
    .draw(c);
}

fn rounded(c: &mut Framebuffer, (x, y, width, height): (i32, i32, u32, u32), color: Rgb565) {
    let rect = Rectangle::new(Point::new(x, y), Size::new(width, height));
    let _ = RoundedRectangle::with_equal_corners(rect, Size::new(8, 8))
        .into_styled(PrimitiveStyle::with_fill(color))
        .draw(c);
}

fn dot(c: &mut Framebuffer, x: i32, y: i32, radius: u32, color: Rgb565) {
    let _ = Circle::with_center(Point::new(x, y), radius * 2 + 1)
        .into_styled(PrimitiveStyle::with_fill(color))
        .draw(c);
}

fn ring(c: &mut Framebuffer, x: i32, y: i32, radius: u32, color: Rgb565) {
    let _ = Circle::with_center(Point::new(x, y), radius * 2 + 1)
        .into_styled(PrimitiveStyle::with_stroke(color, 2))
        .draw(c);
}

fn path(c: &mut Framebuffer, x: i32, y: i32, x2: i32, y2: i32, color: Rgb565, width: u32) {
    let _ = Line::new(Point::new(x, y), Point::new(x2, y2))
        .into_styled(PrimitiveStyle::with_stroke(color, width))
        .draw(c);
}

/// Route in the rider frame: the one the app sent, or, without one, a straight
/// road with the next turn at its distance.
pub(crate) fn route_for(nav: Navigation) -> RouteShape {
    if !nav.route.is_empty() {
        return nav.route;
    }
    let m = nav.meters.min(400) as f32;
    let points: &[(f32, f32)] = if nav.meters > 400 {
        &[(0.0, BEHIND), (0.0, 400.0)]
    } else {
        match nav.maneuver {
            Maneuver::Left => &[(0.0, BEHIND), (0.0, m), (-90.0, m)],
            Maneuver::Right => &[(0.0, BEHIND), (0.0, m), (90.0, m)],
            Maneuver::UTurnLeft => &[(0.0, BEHIND), (0.0, m), (-14.0, m), (-14.0, m - 80.0)],
            Maneuver::UTurnRight => &[(0.0, BEHIND), (0.0, m), (14.0, m), (14.0, m - 80.0)],
            Maneuver::Roundabout => &[(0.0, BEHIND), (0.0, m), (35.0, m + 35.0), (55.0, m + 120.0)],
            Maneuver::Straight | Maneuver::Arrived => &[(0.0, BEHIND), (0.0, 400.0)],
        }
    };
    RouteShape::from_meters(points)
}

pub(crate) fn blend(top: Rgb565, under: Rgb565, alpha: u32) -> Rgb565 {
    let mix = |a: u8, b: u8| ((u32::from(a) * alpha + u32::from(b) * (256 - alpha)) >> 8) as u8;
    Rgb565::new(
        mix(top.r(), under.r()),
        mix(top.g(), under.g()),
        mix(top.b(), under.b()),
    )
}

/// Anti-aliased drawing on the framebuffer. Shapes are given in screen pixels
/// and coverage comes from the distance to each pixel centre, so edges stay smooth on 240 px.
pub(crate) struct MapLayer<'a> {
    pub(crate) pixels: &'a mut [Rgb565],
}

impl MapLayer<'_> {
    const WIDTH: i32 = SIZE as i32;

    fn rows(&self) -> i32 {
        self.pixels.len() as i32 / Self::WIDTH
    }

    fn cover(&mut self, x: i32, y: i32, color: Rgb565, cover: f32) {
        if cover <= 0.004 || !(0..Self::WIDTH).contains(&x) || !(0..self.rows()).contains(&y) {
            return;
        }
        let pixel = &mut self.pixels[(y * Self::WIDTH + x) as usize];
        *pixel = if cover >= 0.996 {
            color
        } else {
            blend(color, *pixel, (cover * 256.0) as u32)
        };
    }

    /// A line from a to b with round ends, its radius tapering from ra to rb.
    pub(crate) fn capsule(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        ra: f32,
        rb: f32,
        color: Rgb565,
        opacity: f32,
    ) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx * dx + dy * dy;
        let (across, along) = if length < 1e-4 { (0.0, 0.0) } else { (dx / length, dy / length) };
        let reach = ra.max(rb) + 1.0;
        let top = (a.1.min(b.1) - reach).floor().max(0.0) as i32;
        let bottom = (a.1.max(b.1) + reach).ceil().min((self.rows() - 1) as f32) as i32;
        for y in top..=bottom {
            let py = y as f32 + 0.5;
            // Only the span of this row that the line can reach.
            let (mut low, mut high) = (a.0.min(b.0), a.0.max(b.0));
            if dy.abs() > 0.01 {
                let t1 = ((py - reach - a.1) / dy).clamp(0.0, 1.0);
                let t2 = ((py + reach - a.1) / dy).clamp(0.0, 1.0);
                let (x1, x2) = (a.0 + dx * t1, a.0 + dx * t2);
                low = x1.min(x2);
                high = x1.max(x2);
            }
            let left = (low - reach).floor().max(0.0) as i32;
            let right = (high + reach).ceil().min((Self::WIDTH - 1) as f32) as i32;
            for x in left..=right {
                let px = x as f32 + 0.5;
                let t = ((px - a.0) * across + (py - a.1) * along).clamp(0.0, 1.0);
                let (qx, qy) = (a.0 + dx * t - px, a.1 + dy * t - py);
                let radius = ra + (rb - ra) * t;
                // The root is slow on the chip, and only the soft edge needs it.
                let far = qx * qx + qy * qy;
                let cover = if radius >= 0.5 && far <= (radius - 0.5) * (radius - 0.5) {
                    1.0
                } else if far >= (radius + 0.5) * (radius + 0.5) {
                    continue;
                } else {
                    (radius - far.sqrt() + 0.5).clamp(0.0, 1.0)
                };
                self.cover(x, y, color, cover * opacity);
            }
        }
    }

    pub(crate) fn disc(&mut self, center: (f32, f32), radius: f32, color: Rgb565, opacity: f32) {
        self.capsule(center, center, radius, radius, color, opacity);
    }

    /// The union of several triangles, so shared edges leave no seam.
    pub(crate) fn triangles(&mut self, shapes: &[[(f32, f32); 3]], color: Rgb565) {
        let points = shapes.iter().flatten();
        let left = points.clone().map(|p| p.0).fold(f32::MAX, f32::min).floor() as i32 - 1;
        let right = points.clone().map(|p| p.0).fold(f32::MIN, f32::max).ceil() as i32 + 1;
        let top = points.clone().map(|p| p.1).fold(f32::MAX, f32::min).floor() as i32 - 1;
        let bottom = points.map(|p| p.1).fold(f32::MIN, f32::max).ceil() as i32 + 1;
        // Each edge as a line (p, q, r): p * x + q * y + r is the distance inwards from it.
        let edges: Vec<[(f32, f32, f32); 3]> = shapes
            .iter()
            .map(|shape| {
                let area = (shape[1].0 - shape[0].0) * (shape[2].1 - shape[0].1)
                    - (shape[2].0 - shape[0].0) * (shape[1].1 - shape[0].1);
                [0, 1, 2].map(|i| {
                    let (a, b) = (shape[i], shape[(i + 1) % 3]);
                    let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                    let unit = area.signum() / ex.hypot(ey).max(1e-3);
                    (-ey * unit, ex * unit, (ey * a.0 - ex * a.1) * unit)
                })
            })
            .collect();
        for y in top.max(0)..=bottom.min(self.rows() - 1) {
            for x in left.max(0)..=right.min(Self::WIDTH - 1) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let mut cover = f32::MIN;
                for shape in &edges {
                    let mut inside = f32::MAX;
                    for &(p, q, r) in shape {
                        inside = inside.min(p * px + q * py + r);
                    }
                    cover = cover.max(inside);
                }
                self.cover(x, y, color, (cover + 0.5).clamp(0.0, 1.0));
            }
        }
    }
}

// RGB565 and coverage of signs 0 to 6, rasterized at 8x per axis by render-signs.cs.
const SIGN_SIZE: usize = 101;
const SIGNS: &[u8; 23 * SIGN_SIZE * SIGN_SIZE * 3] = include_bytes!("../assets/hud-signs.dat");

fn overlay(c: &mut Framebuffer, x: i32, y: i32, ink: Rgb565, alpha: u8) {
    if alpha == 0 { return; }
    let size = i32::from(SIZE);
    if !(0..size).contains(&x) || !(0..size).contains(&y) { return; }
    let pixel = &mut c.pixels[(y * size + x) as usize];
    *pixel = if alpha == 255 { ink } else { blend(ink, *pixel, u32::from(alpha)) };
}

/// A road sign, sharp up to a radius of 50 px: 0 attention, 1 crossing, 2 no parking, 3 no stopping,
/// 4 no left turn, 5 no right turn, 6 camera.
pub(crate) fn badge(c: &mut Framebuffer, x: i32, y: i32, id: u8, radius: f32) {
    let start = usize::from(id.min(22)) * SIGN_SIZE * SIGN_SIZE * 3;
    let reach = radius.ceil() as i32;
    let size = SIGN_SIZE as i32;
    // Positions on the drawn sign in 1/65536 px, blended with weights of 8 bits.
    let scale = (size as f32 / 2.0 / radius * 65536.0) as i32;
    let at = |col: i32, row: i32| -> (u32, u32) {
        if !(0..size).contains(&col) || !(0..size).contains(&row) { return (0, 0); }
        let i = start + (row * size + col) as usize * 3;
        (u32::from(u16::from_le_bytes([SIGNS[i], SIGNS[i + 1]])), u32::from(SIGNS[i + 2]))
    };
    for dy in -reach..=reach {
        let v = dy * scale + (size / 2 << 16);
        let (row, fv) = (v >> 16, (v >> 8 & 255) as u32);
        for dx in -reach..=reach {
            let u = dx * scale + (size / 2 << 16);
            let (col, fu) = (u >> 16, (u >> 8 & 255) as u32);
            let near = [at(col, row), at(col + 1, row), at(col, row + 1), at(col + 1, row + 1)];
            if near.iter().all(|&(_, a)| a == 0) { continue; }
            if near[0].1 == 255 && near.iter().all(|p| *p == near[0]) {
                overlay(c, x + dx, y + dy, color(near[0].0 as u16), 255);
                continue;
            }
            let weights = [(256 - fu) * (256 - fv), fu * (256 - fv), (256 - fu) * fv, fu * fv];
            let (mut sum, mut cover) = ([0u32; 3], 0);
            for ((rgb, a), w) in near.into_iter().zip(weights) {
                let a = a * w >> 6;
                cover += a;
                sum[0] += (rgb >> 11) * a;
                sum[1] += (rgb >> 5 & 63) * a;
                sum[2] += (rgb & 31) * a;
            }
            if cover < 1024 { continue; }
            let [r, g, b] = sum.map(|s| ((s + cover / 2) / cover) as u16);
            overlay(c, x + dx, y + dy, color(r << 11 | g << 5 | b), (cover + 512 >> 10) as u8);
        }
    }
}

fn draw_road_signs(c: &mut Framebuffer, nav: Navigation) {
    let limit = nav.has(LIMIT) && nav.speed_limit > 0;
    if limit {
        views::limit_sign(c, 53, 64, nav.speed_limit, 34.0);
    }
    let camera = nav.has(CAMERA) || nav.sign_type == 6;
    if !camera && !nav.has(HAZARD) { return; }
    badge(c, 42, 135, if camera { 6 } else { nav.sign_type.min(5) }, 34.0);
    if camera && nav.has(HAZARD) {
        badge(c, 101, 45, 0, 17.0);
    }
    if nav.sign_meters > 0 {
        rounded(c, (28, 172, 60, 24), if camera && nav.sign_meters <= 150 { WARNING_BG } else { BG });
        crate::text::centered(c, crate::text::Face::Medium, &format!("{} m", nav.sign_meters), 58, 184, SIGN_WHITE);
    }
}

#[cfg(test)]
pub(crate) fn write_ppm(canvas: &Framebuffer, path: &str) {
    let mut ppm = format!("P6 {SIZE} {SIZE} 255\n").into_bytes();
    let w = usize::from(SIZE);
    for (index, pixel) in canvas.pixels.iter().enumerate() {
        let (x, y) = ((index % w) as i32 - 120, (index / w) as i32 - 120);
        if x * x + y * y > 120 * 120 {
            ppm.extend([0, 0, 0]);
            continue;
        }
        ppm.extend([pixel.r() << 3, pixel.g() << 2, pixel.b() << 3]);
    }
    std::fs::write(path, ppm).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_the_arrival_and_both_speed_badges() {
        let mut canvas = Framebuffer::default();
        paint(
            &mut canvas,
            DisplayState {
                connected: true,
                navigation: Some(Navigation {
                    maneuver: Maneuver::Arrived,
                    speed_tenths: 560,
                    excess: 6,
                    flags: GUIDANCE | SPEED | WARNING | FROM_PHONE,
                    ..Default::default()
                }),
                view: View::Bike,
                ..Default::default()
            },
            None,
        );
        // The end of the route: a tick on a disc, speed and warning at the bottom.
        let pixel = |x: usize, y: usize| canvas.pixels[y * usize::from(SIZE) + x];
        let (dx, sx, wx) = (100, 65, 173);
        assert_eq!(pixel(dx, 75), PANEL);
        assert_eq!(pixel(sx, 206), BG);
        assert_eq!(pixel(wx, 207), WARNING_BG);
    }

    #[test]
    fn decodes_the_route_shape_after_the_packet() {
        let mut bytes = vec![
            1, GUIDANCE, 2, 0, 1, 0, 0, 0, 1, 0, 0, 0, 66, 0, 0, 0, 0, 0, 0, 0,
        ];
        bytes.push(3);
        for value in [0i16, -50, 0, 132, 140, 132] {
            bytes.extend(value.to_le_bytes());
        }
        let nav = Navigation::decode(&bytes).unwrap();
        let points: Vec<_> = nav.route.points().collect();
        assert_eq!(points, [(0.0, -25.0), (0.0, 66.0), (70.0, 66.0)]);
        bytes.pop();
        let nav = Navigation::decode(&bytes).unwrap();
        assert!(nav.route.is_empty() && nav.meters == 66);
    }
}
