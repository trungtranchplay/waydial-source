use crate::faces::{self, Faces};
use crate::hlp::Waze;
use crate::map::MapTexture;
use crate::scene::Vehicle;
use crate::settings::View;
use crate::views;
use crate::navigation::{
    Maneuver, MapPose, Navigation, RouteShape, CAMERA, DEMO, FROM_PHONE, GUIDANCE, HAZARD, LIMIT,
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
    primitives::{Circle, Line, PrimitiveStyle, Rectangle, RoundedRectangle, Triangle},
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
// Tilted map above the 3D scene, in the dark navigation style the app uses.
/// Ground colour near the horizon and at the rider: the map darkens with distance.
const MAP_FAR: Rgb565 = color(0x10c4);
const MAP_BG: Rgb565 = color(0x1947);
const MAP_GRID: Rgb565 = color(0x322b);
const ROUTE_CASING: Rgb565 = color(0x1a77);
const ROUTE_FILL: Rgb565 = color(0x4c7e);
/// Route already behind the rider, greyed out.
const ROUTE_PASSED: Rgb565 = color(0x532f);
const ROUTE_PASSED_CASING: Rgb565 = color(0x2a0c);
const RIDER_BLUE: Rgb565 = color(0x1b9d);
const RIDER_SHADOW: Rgb565 = color(0x0000);
/// The map covers the rows above MAP_BOTTOM and fades into the scene over its last MAP_FADE rows.
const MAP_BOTTOM: i32 = 124;
const MAP_FADE: i32 = 30;
const MAP_TOP_FADE: i32 = 14;
/// A view of the ground plane: screen row of the horizon, distance from the camera to the rider
/// in metres, focal length in pixels, the rider's row, the rows covered and the line widths.
#[derive(Clone, Copy)]
pub(crate) struct Camera {
    horizon: f32,
    depth: f32,
    focal: f32,
    rider_y: i32,
    bottom: i32,
    /// Rows over which the ground comes up from the dark at the horizon.
    fade: f32,
    stroke: f32,
}
/// The small map above the motorcycle, about 1.3 px per metre across at the rider.
const TILT: Camera = Camera {
    horizon: -20.0,
    depth: 89.0,
    focal: 116.0,
    rider_y: 70,
    bottom: MAP_BOTTOM,
    fade: 60.0,
    stroke: 1.0,
};
/// The map on the whole screen, with the rider low so that more road ahead fits.
pub(crate) const FULL: Camera = Camera {
    horizon: -70.0,
    depth: 89.0,
    focal: 142.0,
    rider_y: 156,
    bottom: SIZE as i32,
    fade: 90.0,
    stroke: 1.25,
};
/// Route closer than this behind the rider is cut off.
const BEHIND: f32 = -30.0;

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

pub fn scene_index(state: Navigation, now: u64) -> usize {
    let scene = if state.meters > 130 {
        0
    } else {
        match state.maneuver {
            Maneuver::Left | Maneuver::UTurnLeft => 1,
            Maneuver::Right | Maneuver::UTurnRight => 2,
            Maneuver::Roundabout => 3,
            _ => 0,
        }
    };
    scene * 16 + (now * 12 / 1000 % 16) as usize
}

pub fn paint(
    canvas: &mut Framebuffer,
    state: DisplayState,
    has_scene: bool,
    map: Option<&MapTexture>,
) {
    let free = state.update == Update::Idle && state.passkey.is_none();
    if state.lighting && free {
        faces::paint_light(canvas, state.light);
        return;
    }
    let picked = (state.picked && free).then_some(state.view);
    paint_state(canvas, state, has_scene, map);
    if let Some(view) = picked {
        views::paint_name(canvas, view);
    }
}

fn paint_state(
    canvas: &mut Framebuffer,
    state: DisplayState,
    has_scene: bool,
    map: Option<&MapTexture>,
) {
    let nav = state.navigation.unwrap_or_default();
    let demo = nav.has(DEMO);
    let phone = nav.has(FROM_PHONE);
    if !has_scene {
        canvas.pixels.fill(BG);
        ring(canvas, CENTER, CENTER, 117, PANEL);
        let brand = if phone {
            "WAYDIAL"
        } else if demo {
            "WAYDIAL  DEMO"
        } else {
            "WAYDIAL"
        };
        label(canvas, brand, CENTER, 23, 1, WHITE);
    }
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
    if state.view != View::Bike {
        match state.navigation {
            None => views::paint_waiting(canvas, state.connected),
            Some(nav) if state.view == View::Map => views::paint_map(canvas, &state, nav, map),
            Some(nav) => views::paint_turn(canvas, &state, nav),
        }
        return;
    }
    // 3D view while guiding: tilted route map above the scene, turn and speed on the right.
    let side_hud = has_scene && nav.maneuver != Maneuver::Arrived;
    if nav.has(GUIDANCE) {
        if nav.maneuver == Maneuver::Arrived {
            dot(canvas, CENTER, 79, 35, PANEL);
            path(canvas, 103, 80, 115, 91, MINT, 6);
            path(canvas, 115, 91, 139, 66, MINT, 6);
            label(canvas, nav.maneuver.label(), CENTER, 127, 2, WHITE);
        } else {
            let distance = if nav.meters < 1000 {
                format!("{} m", nav.meters)
            } else {
                let tenths = (nav.meters + 50) / 100;
                format!("{}.{} km", tenths / 10, tenths % 10)
            };
            if has_scene {
                draw_tilt_map(canvas, nav, f32::from(state.travelled_dm) / 10.0, map);
                draw_side_hud(canvas, nav, &distance);
            } else {
                dot(canvas, CENTER, 75, 35, PANEL);
                arrow(canvas, CENTER, 75, nav.maneuver, MINT);
                label(canvas, &distance, CENTER, 122, 3, WHITE);
            }
        }
    } else if side_hud {
        // Free driving has real alerts and speed but no route: only the map, once it is here.
        if map.is_some() && nav.pose.is_some() {
            draw_tilt_map(canvas, nav, f32::from(state.travelled_dm) / 10.0, map);
        }
        draw_speed_panel(canvas, nav, 97);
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
    if has_scene && (demo || phone) {
        rounded(canvas, (80, 16, 80, 15), BG);
        label(
            canvas,
            if phone { "WAYDIAL" } else { "DEMO" },
            CENTER,
            19,
            1,
            WHITE,
        );
    }
    if nav.has(SPEED) && !side_hud {
        rounded(canvas, (37, 195, 56, 15), BG);
        label(
            canvas,
            &format!("{} km/h", (nav.speed_tenths + 5) / 10),
            65,
            198,
            1,
            WHITE,
        );
    }
    if nav.has(WARNING) && !side_hud {
        rounded(canvas, (141, 195, 64, 15), WARNING_BG);
        label(
            canvas,
            &format!("VUOT +{}", nav.excess),
            173,
            198,
            1,
            ORANGE,
        );
    }
    if side_hud { views::bike_signs(canvas, &state, nav); } else { draw_road_signs(canvas, nav); }
    if side_hud && !state.waydial {
        views::paint_no_map(canvas, 18);
    }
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

fn triangle(c: &mut Framebuffer, a: (i32, i32), b: (i32, i32), d: (i32, i32), color: Rgb565) {
    let _ = Triangle::new(
        Point::new(a.0, a.1),
        Point::new(b.0, b.1),
        Point::new(d.0, d.1),
    )
    .into_styled(PrimitiveStyle::with_fill(color))
    .draw(c);
}

fn arrow(c: &mut Framebuffer, x: i32, y: i32, turn: Maneuver, color: Rgb565) {
    if turn == Maneuver::Straight {
        path(c, x, y + 12, x, y - 5, color, 5);
        triangle(c, (x, y - 12), (x - 8, y - 1), (x + 8, y - 1), color);
    } else if turn == Maneuver::Roundabout {
        ring(c, x, y, 9, color);
        triangle(c, (x + 12, y - 2), (x + 4, y - 12), (x + 2, y - 2), color);
    } else {
        let side = if turn.is_left() { -1 } else { 1 };
        path(c, x - 6 * side, y + 12, x - 6 * side, y - 2, color, 5);
        path(c, x - 6 * side, y - 3, x + 5 * side, y - 3, color, 5);
        if turn.is_uturn() {
            path(c, x + 5 * side, y - 2, x + 5 * side, y + 6, color, 4);
            triangle(
                c,
                (x + 5 * side, y + 12),
                (x + 5 * side - 5, y + 2),
                (x + 5 * side + 5, y + 2),
                color,
            );
        } else {
            triangle(
                c,
                (x + 14 * side, y - 3),
                (x + 4 * side, y - 11),
                (x + 4 * side, y + 5),
                color,
            );
        }
    }
}

fn draw_side_hud(c: &mut Framebuffer, nav: Navigation, distance: &str) {
    const X: i32 = 189;
    rounded(c, (X - 36, 74, 72, 58), PANEL);
    arrow(c, X, 92, nav.maneuver, MINT);
    let face = if crate::text::width(crate::text::Face::Large, distance) < 70 { crate::text::Face::Large } else { crate::text::Face::Medium };
    crate::text::centered(c, face, distance, X, 118, WHITE);
    draw_speed_panel(c, nav, 136);
}

fn draw_speed_panel(c: &mut Framebuffer, nav: Navigation, top: i32) {
    const X: i32 = 187;
    rounded(c, (X - 34, top, 68, 60), if nav.has(WARNING) { WARNING_BG } else { PANEL });
    let value = views::speed_text(nav);
    let face = if value.len() > 2 { crate::text::Face::Large } else { crate::text::Face::Huge };
    crate::text::centered(c, face, &value, X, top + 22, WHITE);
    crate::text::centered(c, crate::text::Face::Small, "km/h", X, top + 49, WHITE);
}

/// Route in the rider frame: the one the app sent, or, without one, a straight
/// road with the next turn at its distance.
fn route_for(nav: Navigation) -> RouteShape {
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

impl Camera {
    /// Ground point (right, forward metres from the rider) to screen.
    fn project(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let z = y + self.depth;
        (
            CENTER as f32 + x * self.focal / z,
            self.horizon + (self.rider_y as f32 - self.horizon) * self.depth / z,
        )
    }

    /// Screen radius of something `pixels` wide at the rider, seen `y` metres ahead.
    fn radius(&self, pixels: f32, y: f32) -> f32 {
        (self.stroke * pixels / 2.0 * self.depth / (y + self.depth)).max(0.8)
    }
}

/// Cuts a ground segment to the part ahead of BEHIND.
fn clip_segment(a: (f32, f32), b: (f32, f32)) -> Option<((f32, f32), (f32, f32))> {
    let cut = |p: (f32, f32), q: (f32, f32)| {
        let t = (BEHIND - p.1) / (q.1 - p.1);
        (p.0 + (q.0 - p.0) * t, BEHIND)
    };
    match (a.1 >= BEHIND, b.1 >= BEHIND) {
        (true, true) => Some((a, b)),
        (false, false) => None,
        (true, false) => Some((a, cut(a, b))),
        (false, true) => Some((cut(b, a), b)),
    }
}

pub(crate) fn blend(top: Rgb565, under: Rgb565, alpha: u32) -> Rgb565 {
    let mix = |a: u8, b: u8| ((u32::from(a) * alpha + u32::from(b) * (256 - alpha)) >> 8) as u8;
    Rgb565::new(
        mix(top.r(), under.r()),
        mix(top.g(), under.g()),
        mix(top.b(), under.b()),
    )
}

/// Smooth 0..256 ramp, eased at both ends.
fn ease(t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t) * 256.0) as u32
}

/// Anti-aliased drawing on the top rows of the framebuffer. Shapes are given in screen pixels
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
                let t = if length < 1e-4 {
                    0.0
                } else {
                    (((px - a.0) * dx + (py - a.1) * dy) / length).clamp(0.0, 1.0)
                };
                let (qx, qy) = (a.0 + dx * t - px, a.1 + dy * t - py);
                let radius = ra + (rb - ra) * t;
                let cover = (radius - (qx * qx + qy * qy).sqrt() + 0.5).clamp(0.0, 1.0);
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
        for y in top.max(0)..=bottom.min(self.rows() - 1) {
            for x in left.max(0)..=right.min(Self::WIDTH - 1) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let cover = shapes
                    .iter()
                    .map(|shape| {
                        let area = (shape[1].0 - shape[0].0) * (shape[2].1 - shape[0].1)
                            - (shape[2].0 - shape[0].0) * (shape[1].1 - shape[0].1);
                        let side = area.signum();
                        (0..3)
                            .map(|i| {
                                let (a, b) = (shape[i], shape[(i + 1) % 3]);
                                let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                                side * (ex * (py - a.1) - ey * (px - a.0)) / ex.hypot(ey).max(1e-3)
                            })
                            .fold(f32::MAX, f32::min)
                    })
                    .fold(f32::MIN, f32::max);
                self.cover(x, y, color, (cover + 0.5).clamp(0.0, 1.0));
            }
        }
    }
}

/// Without a map patch: a faint grid that scrolls toward the rider and fades with distance.
fn draw_grid(map: &mut MapLayer, nav: Navigation, travelled: f32, camera: Camera) {
    let shift = (nav.meters as f32 - travelled).rem_euclid(30.0);
    for step in 0..12 {
        let y = step as f32 * 30.0 + shift - 30.0;
        if y >= BEHIND {
            let opacity = 0.75 * (1.0 - y / 360.0).clamp(0.0, 1.0);
            map.capsule(
                camera.project((-260.0, y)),
                camera.project((260.0, y)),
                0.5,
                0.5,
                MAP_GRID,
                opacity,
            );
        }
    }
    for x in [-150.0, -90.0, -40.0, 40.0, 90.0, 150.0] {
        for (from, to) in [(BEHIND, 60.0), (60.0, 160.0), (160.0, 320.0)] {
            let opacity = 0.7 * (1.0 - from / 360.0);
            map.capsule(
                camera.project((x, from)),
                camera.project((x, to)),
                0.5,
                0.5,
                MAP_GRID,
                opacity,
            );
        }
    }
}

/// The real map on the ground, darker toward the horizon.
fn draw_ground(
    canvas: &mut Framebuffer,
    map: &MapTexture,
    pose: MapPose,
    travelled: f32,
    camera: Camera,
) {
    let width = usize::from(SIZE);
    let far = MAP_FAR.into_storage();
    let mut row = [0u16; SIZE as usize];
    for y in 0..camera.bottom {
        let rise = (camera.rider_y as f32 - camera.horizon) * camera.depth;
        let z_at = |y: f32| rise / (y - camera.horizon);
        let z = z_at(y as f32 + 0.5);
        let alpha = ((y as f32 + 14.0) / camera.fade).clamp(0.0, 1.0) * 32.0;
        let pixels = &mut canvas.pixels[y as usize * width..(y as usize + 1) * width];
        for (raw, pixel) in row.iter_mut().zip(pixels.iter()) {
            *raw = pixel.into_storage();
        }
        let depth_step = z - z_at(y as f32 + 1.5);
        map.row(
            pose,
            z - camera.depth + travelled,
            z / camera.focal,
            depth_step,
            alpha as u32,
            far,
            &mut row,
        );
        for (raw, pixel) in row.iter().zip(pixels) {
            *pixel = color(*raw);
        }
    }
}

/// The ground, the route on it and the rider.
pub(crate) fn draw_map(
    canvas: &mut Framebuffer,
    nav: Navigation,
    travelled: f32,
    map: Option<&MapTexture>,
    camera: Camera,
) {
    let width = usize::from(SIZE);
    // Ground: darker toward the horizon, lightest at the rider.
    for row in 0..camera.bottom {
        let alpha = ease(row as f32 / camera.rider_y as f32);
        let shade = blend(MAP_BG, MAP_FAR, alpha);
        canvas.pixels[row as usize * width..(row as usize + 1) * width].fill(shade);
    }
    let real = map.zip(nav.pose).filter(|(map, pose)| map.id() == pose.id);
    if let Some((map, pose)) = real {
        draw_ground(canvas, map, pose, travelled, camera);
    }
    let mut map = MapLayer {
        pixels: &mut canvas.pixels[..camera.bottom as usize * width],
    };
    if real.is_none() {
        draw_grid(&mut map, nav, travelled, camera);
    }
    // Route: the part already ridden in grey, the part ahead in blue, each on a darker casing.
    // A route guessed from the turn alone would not follow the streets of the real map.
    let route = if real.is_some() { nav.route } else { route_for(nav) };
    let points: Vec<(f32, f32)> = route
        .points()
        .map(|(x, y)| (x, y - travelled))
        .collect();
    let mut segments = Vec::new();
    for pair in points.windows(2) {
        let Some((a, b)) = clip_segment(pair[0], pair[1]) else {
            continue;
        };
        if (a.1 < 0.0) != (b.1 < 0.0) {
            let t = -a.1 / (b.1 - a.1);
            let middle = (a.0 + (b.0 - a.0) * t, 0.0);
            segments.push((a, middle, a.1 < 0.0));
            segments.push((middle, b, b.1 < 0.0));
        } else {
            segments.push((a, b, a.1 < 0.0));
        }
    }
    for (stroke, ahead, passed) in [
        (13.0, ROUTE_CASING, ROUTE_PASSED_CASING),
        (8.0, ROUTE_FILL, ROUTE_PASSED),
    ] {
        // Ridden part first, so the route ahead sits on top where they meet.
        for behind in [true, false] {
            for &(a, b, is_behind) in segments.iter().filter(|s| s.2 == behind) {
                let color = if is_behind { passed } else { ahead };
                map.capsule(
                    camera.project(a),
                    camera.project(b),
                    camera.radius(stroke, a.1),
                    camera.radius(stroke, b.1),
                    color,
                    1.0,
                );
            }
        }
    }
    // Rider: a blue chevron on a white disc with a soft shadow, pointing up the route.
    let (cx, cy) = (CENTER as f32, camera.rider_y as f32);
    map.disc((cx, cy + 2.0), 14.5, RIDER_SHADOW, 0.35);
    map.disc((cx, cy + 1.0), 13.5, RIDER_SHADOW, 0.35);
    map.disc((cx, cy), 12.5, SIGN_WHITE, 1.0);
    map.triangles(
        &[
            [(cx, cy - 9.0), (cx - 8.0, cy + 8.0), (cx, cy + 3.5)],
            [(cx, cy - 9.0), (cx, cy + 3.5), (cx + 8.0, cy + 8.0)],
        ],
        RIDER_BLUE,
    );
}

fn draw_tilt_map(
    canvas: &mut Framebuffer,
    nav: Navigation,
    travelled: f32,
    map: Option<&MapTexture>,
) {
    let width = usize::from(SIZE);
    let fade_start = (MAP_BOTTOM - MAP_FADE) as usize;
    let scene: Vec<Rgb565> =
        canvas.pixels[fade_start * width..MAP_BOTTOM as usize * width].to_vec();
    draw_map(canvas, nav, travelled, map, TILT);
    // Fade the top into the dial and the bottom into the scene, eased so there is no seam.
    for row in 0..MAP_TOP_FADE {
        let alpha = ease(row as f32 / MAP_TOP_FADE as f32);
        for pixel in &mut canvas.pixels[row as usize * width..(row as usize + 1) * width] {
            *pixel = blend(*pixel, BG, alpha);
        }
    }
    for (index, under) in scene.chunks_exact(width).enumerate() {
        let alpha = 256 - ease((index as f32 + 0.5) / MAP_FADE as f32);
        let row = fade_start + index;
        for (pixel, &under) in canvas.pixels[row * width..(row + 1) * width]
            .iter_mut()
            .zip(under)
        {
            *pixel = blend(*pixel, under, alpha);
        }
    }
}

// RGB565 and coverage of signs 0 to 6, rasterized at 8x per axis by render-signs.cs.
const SIGN_SIZE: usize = 101;
const SIGNS: &[u8; 23 * SIGN_SIZE * SIGN_SIZE * 3] = include_bytes!("../assets/hud-signs.dat");

fn overlay(c: &mut Framebuffer, x: i32, y: i32, ink: Rgb565, alpha: u8) {
    if alpha == 0 || !(0..240).contains(&x) || !(0..240).contains(&y) { return; }
    let pixel=&mut c.pixels[(y*240+x) as usize];
    *pixel=if alpha==255 {ink} else {blend(ink,*pixel,u32::from(alpha))};
}

/// A road sign at any radius up to 50 px: 0 attention, 1 crossing, 2 no parking, 3 no stopping,
/// 4 no left turn, 5 no right turn, 6 camera.
pub(crate) fn badge(c: &mut Framebuffer, x: i32, y: i32, id: u8, radius: f32) {
    let start = usize::from(id.min(22)) * SIGN_SIZE * SIGN_SIZE * 3;
    let reach = radius.ceil() as i32;
    let size = SIGN_SIZE as i32;
    let scale = size as f32 / 2.0 / radius;
    let at = |col: i32, row: i32| -> (u16, f32) {
        if !(0..size).contains(&col) || !(0..size).contains(&row) { return (0, 0.0); }
        let i = start + (row * size + col) as usize * 3;
        (u16::from_le_bytes([SIGNS[i], SIGNS[i + 1]]), f32::from(SIGNS[i + 2]))
    };
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let (u, v) = (dx as f32 * scale + (size / 2) as f32, dy as f32 * scale + (size / 2) as f32);
            let (fu, fv) = (u - u.floor(), v - v.floor());
            let (mut sum, mut cover) = ([0.0f32; 3], 0.0);
            for (ox, oy, w) in [(0, 0, (1.0 - fu) * (1.0 - fv)), (1, 0, fu * (1.0 - fv)), (0, 1, (1.0 - fu) * fv), (1, 1, fu * fv)] {
                let (rgb, a) = at(u.floor() as i32 + ox, v.floor() as i32 + oy);
                let a = a * w;
                cover += a;
                sum[0] += f32::from(rgb >> 11) * a;
                sum[1] += f32::from(rgb >> 5 & 63) * a;
                sum[2] += f32::from(rgb & 31) * a;
            }
            if cover < 1.0 { continue; }
            let [r, g, b] = sum.map(|s| (s / cover).round() as u16);
            overlay(c, x + dx, y + dy, color(r << 11 | g << 5 | b), cover.round() as u8);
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
    for (index, pixel) in canvas.pixels.iter().enumerate() {
        let (x, y) = ((index % 240) as i32 - 120, (index / 240) as i32 - 120);
        if x * x + y * y > 120 * 120 {
            ppm.extend([0, 0, 0]);
        } else {
            ppm.extend([pixel.r() << 3, pixel.g() << 2, pixel.b() << 3]);
        }
    }
    std::fs::write(path, ppm).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_the_plain_turn_and_both_speed_badges() {
        let mut canvas = Framebuffer::default();
        paint(
            &mut canvas,
            DisplayState {
                connected: true,
                navigation: Some(Navigation {
                    maneuver: Maneuver::Right,
                    meters: 30,
                    speed_tenths: 560,
                    excess: 6,
                    flags: GUIDANCE | SPEED | WARNING | FROM_PHONE,
                    ..Default::default()
                }),
                view: View::Bike,
                ..Default::default()
            },
            false,
            None,
        );
        // Without scene frames: a large turn arrow on a disc, speed and warning at the bottom.
        let pixel = |x: usize, y: usize| canvas.pixels[y * usize::from(SIZE) + x];
        assert_eq!(pixel(100, 75), PANEL);
        assert_eq!(pixel(65, 206), BG);
        assert_eq!(pixel(173, 207), WARNING_BG);
    }

    #[test]
    fn draws_speed_limit_and_camera_signs() {
        let mut canvas = Framebuffer::default();
        paint(
            &mut canvas,
            DisplayState {
                connected: true,
                navigation: Some(Navigation {
                    maneuver: Maneuver::Straight,
                    meters: 120,
                    speed_tenths: 500,
                    speed_limit: 60,
                    flags: GUIDANCE | SPEED | FROM_PHONE | LIMIT | CAMERA | HAZARD,
                    ..Default::default()
                }),
                view: View::Bike,
                ..Default::default()
            },
            true,
            None,
        );
        let pixel = |x: usize, y: usize| canvas.pixels[y * usize::from(SIZE) + x];
        // 3D view: signs stack on the left, turn and speed sit on the right over a dark map.
        let red = |x, y| { let p = pixel(x, y); p.r() > 24 && p.g() < 20 };
        assert!(red(53, 34) && red(42, 104));
        assert_eq!(pixel(218, 100), PANEL);
        assert_eq!(pixel(CENTER as usize, TILT.rider_y as usize - 4), RIDER_BLUE);
        assert_eq!(pixel(CENTER as usize, 42), ROUTE_FILL);
        assert_eq!(pixel(100, TILT.rider_y as usize + 4), MAP_BG);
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

#[cfg(test)]
mod preview {
    use super::*;
    use crate::scene::Frames;

    #[test]
    fn bubble_crossing_with_distance() {
        let nav = Navigation {
            maneuver: Maneuver::Right, meters: 66, speed_tenths: 310,
            speed_limit: 50, sign_type: 1, sign_meters: 300,
            flags: GUIDANCE | SPEED | LIMIT | HAZARD | DEMO,
            ..Default::default()
        };
        let mut canvas = Framebuffer::default();
        assert!(Frames::default().paint(Default::default(), scene_index(nav, 0), &mut canvas));
        paint(&mut canvas, DisplayState {
            connected: true, navigation: Some(nav), view: View::Bike, ..Default::default()
        }, true, None);
        assert!(canvas.pixels[64 * 240 + 23].r() > 24);
        let blue = canvas.pixels[106 * 240 + 31];
        assert!(blue.b() > 16 && blue.r() < 4);
        assert!((150..170).any(|y| canvas.pixels[y * 240 + 30..y * 240 + 86].contains(&SIGN_WHITE)));
        if let Ok(dir) = std::env::var("WAYDIAL_PREVIEW") {
            write_ppm(&canvas, &format!("{dir}/bubble.ppm"));
        }
    }

    #[test]
    fn waze_camera_frames() {
        for (name,turn,speed,meters) in [("hud-turn",GUIDANCE,470,890),("hud-free",0,0,890),("hud-close",GUIDANCE,690,80)] {
            let nav = Navigation {
                maneuver: if turn!=0 { Maneuver::Right } else { Maneuver::Straight },
                meters: 90, speed_tenths: speed, speed_limit:60, sign_type:6, sign_meters:meters,
                flags: turn | SPEED | LIMIT | CAMERA | if speed>600 { WARNING } else { 0 },
                excess:9, ..Default::default()
            };
            let mut canvas=Framebuffer::default();
            assert!(Frames::default().paint(Default::default(), scene_index(nav,0),&mut canvas));
            paint(&mut canvas,DisplayState {connected:true,navigation:Some(nav),view:View::Bike,..Default::default()},true,None);
            assert!(canvas.pixels[64*240+23].r() > 24 && canvas.pixels[135*240+11].r() > 24);
            assert!((175..195).any(|y|canvas.pixels[y*240+30..y*240+86].contains(&SIGN_WHITE)));
            if let Ok(dir)=std::env::var("WAYDIAL_PREVIEW") { write_ppm(&canvas,&format!("{dir}/{name}.ppm")); }
        }
    }

    /// Draws recorded packets (<name>.nav) on their map patches (<name>.map) from WAYDIAL_MAPS.
    #[test]
    #[ignore]
    fn write_map_frames() {
        let (Ok(dir), Ok(maps)) = (
            std::env::var("WAYDIAL_PREVIEW"),
            std::env::var("WAYDIAL_MAPS"),
        ) else {
            return;
        };
        for entry in std::fs::read_dir(maps).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|kind| kind != "nav") {
                continue;
            }
            let nav = Navigation::decode(&std::fs::read(&path).unwrap()).unwrap();
            let patch = std::fs::read(path.with_extension("map")).unwrap();
            let map =
                MapTexture::decode(nav.pose.unwrap().id, &patch, &mut Default::default()).unwrap();
            let mut canvas = Framebuffer::default();
            assert!(Frames::default().paint(Default::default(), scene_index(nav, 0), &mut canvas));
            let state = DisplayState {
                connected: true,
                navigation: Some(nav),
                view: View::Bike,
                ..Default::default()
            };
            paint(&mut canvas, state, true, Some(&map));
            let name = path.file_stem().unwrap().to_string_lossy();
            write_ppm(&canvas, &format!("{dir}/map-{name}.ppm"));
        }
    }


    /// Writes sample 3D frames as PPM files for a visual check:
    /// WAYDIAL_PREVIEW=<dir> cargo test --lib preview -- --ignored
    #[test]
    #[ignore]
    fn write_3d_frames() {
        let Ok(dir) = std::env::var("WAYDIAL_PREVIEW") else {
            return;
        };
        let curve = RouteShape::from_meters(&[
            (0.0, -25.0),
            (0.0, 0.0),
            (4.0, 40.0),
            (14.0, 66.0),
            (70.0, 70.0),
            (120.0, 140.0),
            (130.0, 260.0),
        ]);
        let cases = [
            (
                "right66",
                Maneuver::Right,
                66,
                RouteShape::default(),
                LIMIT | CAMERA,
            ),
            ("curve", Maneuver::Right, 66, curve, LIMIT),
            ("left240", Maneuver::Left, 240, RouteShape::default(), 0),
            (
                "straight",
                Maneuver::Straight,
                900,
                RouteShape::default(),
                FROM_PHONE,
            ),
            ("hazard", Maneuver::Left, 150, RouteShape::default(), HAZARD),
            (
                "all-signs",
                Maneuver::Right,
                66,
                curve,
                LIMIT | CAMERA | HAZARD | WARNING,
            ),
        ];
        for (name, maneuver, meters, route, extra) in cases {
            let nav = Navigation {
                maneuver,
                meters,
                speed_tenths: if extra & WARNING != 0 { 620 } else { 380 },
                excess: if extra & WARNING != 0 { 12 } else { 0 },
                speed_limit: if extra & LIMIT != 0 { 50 } else { 0 },
                flags: GUIDANCE | SPEED | extra,
                route,
                ..Default::default()
            };
            let mut canvas = Framebuffer::default();
            let mut frames = Frames::default();
            assert!(frames.paint(Default::default(), scene_index(nav, 0), &mut canvas));
            let state = DisplayState {
                connected: true,
                navigation: Some(nav),
                view: View::Bike,
                ..Default::default()
            };
            paint(&mut canvas, state, true, None);
            write_ppm(&canvas, &format!("{dir}/{name}.ppm"));
        }
    }
}
