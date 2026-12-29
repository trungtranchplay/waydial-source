//! The road ahead: the street map on the ground with the rider's own vehicle on it, near and low for
//! the 3D view, from higher up for the map view.
use super::*;
use crate::navigation::MapPose;
use crate::scene::Vehicle;
use crate::screen::{route_for, BEHIND};
use embedded_graphics::prelude::IntoStorage;

/// Made by render-vehicles.py: each vehicle straight, leaning left, leaning right, and small.
const VEHICLES: &[u8] = include_bytes!("../../assets/vehicles.dat");
const SMALL: usize = 3;

/// The night sky and the light over the horizon, which far ground fades into.
const SKY: Rgb565 = color(0x0863);
const GLOW: Rgb565 = color(0x29eb);
/// What the far end of the map view fades into.
const DUSK: Rgb565 = color(0x10c4);
const LAND: Rgb565 = color(0x1967);
const LINE: Rgb565 = color(0x322b);
const ROUTE_EDGE: Rgb565 = color(0x11d1);
const ROUTE_INK: Rgb565 = color(0x3c1f);
const CHEVRON: Rgb565 = color(0xae9f);
const GATE: Rgb565 = color(0x1b1a);
const WALL: Rgb565 = color(0x29e9);
const SIDE: Rgb565 = color(0x1947);
const ROOF: Rgb565 = color(0x42ce);
const EAVES: Rgb565 = color(0x5bb2);

/// Sizes on the ground and in the picture were chosen on a page half as large again.
const K: f32 = 2.0 / 3.0;

/// A rounded rectangle with smooth corners.
pub(crate) fn plate(c: &mut Framebuffer, (left, top): (i32, i32), (right, bottom): (i32, i32), radius: f32, ink: Rgb565, opacity: f32) {
    let (cx, cy) = ((left + right) as f32 / 2.0, (top + bottom) as f32 / 2.0);
    let (hx, hy) = ((right - left) as f32 / 2.0 - radius, (bottom - top) as f32 / 2.0 - radius);
    let rows = 0..i32::from(SIZE);
    for y in top.max(rows.start)..bottom.min(rows.end) {
        let dy = ((y as f32 + 0.5 - cy).abs() - hy).max(0.0);
        let Some(row) = c.row_mut(y) else { continue };
        for x in left.max(0)..right.min(row.len() as i32) {
            let dx = ((x as f32 + 0.5 - cx).abs() - hx).max(0.0);
            let pixel = &mut row[x as usize];
            if opacity == 1.0 && dx + dy <= radius - 0.5 {
                *pixel = ink;
                continue;
            }
            let far = if dx == 0.0 || dy == 0.0 { dx + dy } else { (dx * dx + dy * dy).sqrt() };
            let cover = (radius - far + 0.5).clamp(0.0, 1.0) * opacity;
            *pixel = if cover >= 0.996 { ink } else { blend(ink, *pixel, (cover * 256.0) as u32) };
        }
    }
}

/// A level camera above and behind the rider, so that upright edges stay upright on the screen.
struct Road {
    centre: f32,
    horizon: f32,
    /// Pixels per metre at one metre from the camera.
    focal: f32,
    /// Metres from the camera forward to the rider, and down to the ground.
    depth: f32,
    height: f32,
    /// Metres ridden since the packet.
    travelled: f32,
    /// The colour far ground takes on.
    far: Rgb565,
}

impl Road {
    /// `scale` is pixels per metre at the rider, who stands on row `rider`.
    fn new((horizon, rider): (f32, f32), scale: f32, depth: f32, state: &DisplayState, far: Rgb565) -> Self {
        Self {
            centre: f32::from(SIZE) / 2.0,
            horizon,
            focal: scale * depth,
            depth,
            height: (rider - horizon) / scale,
            travelled: f32::from(state.travelled_dm) / 10.0,
            far,
        }
    }

    /// Metres from the camera to the ground seen at row `y`.
    fn distance(&self, y: f32) -> f32 {
        self.height * self.focal / (y - self.horizon)
    }

    /// A point given as metres right, ahead of the rider and above the ground.
    fn place(&self, (x, y): (f32, f32), up: f32) -> (f32, f32) {
        let scale = self.focal / (y + self.depth);
        (self.centre + x * scale, self.horizon + (self.height - up) * scale)
    }

    /// 0 for clear ground to 1 for what is lost in the distance.
    fn haze(&self, ahead: f32, y: f32) -> f32 {
        if self.horizon > 0.0 {
            (((ahead - 70.0) / 330.0).max(0.0)).powf(0.8).min(0.93)
        } else {
            // The map view darkens towards the top of the screen instead.
            let clear = (self.height * self.focal / self.depth + self.horizon) * 0.5;
            ((1.0 - y / clear) * 0.9).clamp(0.0, 0.9)
        }
    }

    fn sky_and_ground(&self, c: &mut Framebuffer, nav: Navigation, map: Option<(&MapTexture, MapPose)>) {
        let mut raw = [0u16; SIZE as usize];
        for y in 0..i32::from(SIZE) {
            let middle = y as f32 + 0.5;
            let Some(row) = c.row_mut(y) else { continue };
            if middle <= self.horizon + 0.6 {
                let up = ((self.horizon - middle) / (60.0 * K)).clamp(0.0, 1.0);
                row.fill(blend(SKY, self.far, (up * 256.0) as u32));
                continue;
            }
            let (near, next) = (self.distance(middle), self.distance(middle + 1.0));
            let ahead = near - self.depth;
            let haze = self.haze(ahead, middle);
            let land = blend(self.far, LAND, (haze * 256.0) as u32);
            let step = near / self.focal;
            if let Some((map, pose)) = map {
                let raw = &mut raw[..row.len()];
                raw.fill(land.into_storage());
                let clear = ((1.0 - haze) * 32.0) as u32;
                map.row(pose, ahead + self.travelled, step, near - next, clear, self.far.into_storage(), raw);
                for (pixel, raw) in row.iter_mut().zip(raw) {
                    *pixel = color(*raw);
                }
                continue;
            }
            // Without a map: lines every 30 m that come nearer as the rider moves.
            let line = blend(self.far, LINE, (haze * 256.0) as u32);
            let mark = |metres: f32| ((metres - self.depth + self.travelled - nav.meters as f32) / 30.0).floor();
            row.fill(if mark(near) != mark(next) { line } else { land });
            for lane in -8..=8 {
                let x = self.centre + (lane as f32 * 40.0 + 20.0) / step;
                if let Some(pixel) = (x >= 0.0).then(|| row.get_mut(x as usize)).flatten() {
                    *pixel = line;
                }
            }
        }
    }

    /// Low houses on the footprints of the map. Column by column from near to far, each step hides
    /// what lies behind it, so nothing is drawn twice.
    fn houses(&self, c: &mut Framebuffer, map: &MapTexture, pose: MapPose) {
        struct Step {
            z: f32,
            scale: f32,
            /// Houses near the rider are kept low to leave the road in sight.
            low: f32,
            inks: [Rgb565; 4],
        }
        let mut steps = vec![];
        let mut z = self.depth - 14.0;
        while z < self.depth + 330.0 {
            let ahead = z - self.depth;
            let haze = (self.haze(ahead + 30.0, 0.0) * 256.0) as u32;
            let inks = [WALL, SIDE, ROOF, EAVES].map(|ink| blend(self.far, ink, haze));
            steps.push(Step { z, scale: self.focal / z, low: ((ahead + 18.0) / 45.0).clamp(0.12, 1.0), inks });
            z += z / 45.0;
        }
        let view = map.view(pose, self.travelled);
        let (width, bottom) = (usize::from(SIZE), i32::from(SIZE));
        for x in 0..width {
            let aside = (x as f32 + 0.5 - self.centre) / self.focal;
            let inwards = if aside > 0.0 { -1.2 } else { 1.2 };
            let mut covered = bottom;
            let (mut before, mut last_z) = (0.0f32, 0.0f32);
            for step in &steps {
                let tall = view.house(aside * step.z, step.z - self.depth);
                if tall == 0.0 {
                    before = 0.0;
                    last_z = step.z;
                    continue;
                }
                let top = |scale: f32| self.horizon + (self.height - tall * step.low) * scale;
                let mut column = |from: i32, to: i32, ink: Rgb565| {
                    let mut at = from.max(0) as usize * width + x;
                    for _ in from.max(0)..to {
                        let pixel = &mut c.pixels[at];
                        // The way shows through the houses in front of it. Nothing else is as blue.
                        let route = pixel.b() >= pixel.r() + 12 || (pixel.b() > 24 && pixel.b() >= pixel.r() + 8);
                        *pixel = if route { blend(*pixel, ink, 158) } else { ink };
                        at += width;
                    }
                };
                if (tall - before).abs() > 0.4 {
                    // Find where the wall stands between the last step and this one.
                    let (mut open, mut wall) = (last_z.max(self.depth - 14.0), step.z);
                    for _ in 0..3 {
                        let half = (open + wall) / 2.0;
                        if view.house(aside * half, half - self.depth) == tall { wall = half } else { open = half }
                    }
                    let scale = self.focal / wall;
                    let foot = (self.horizon + self.height * scale) as i32;
                    let edge = top(scale) as i32;
                    let side = view.house(aside * wall + inwards, wall - self.depth) == 0.0;
                    if edge < covered {
                        column(edge, foot.min(covered), step.inks[usize::from(side)]);
                        column(edge, (edge + 1).min(covered), step.inks[3]);
                        covered = edge;
                    }
                }
                let edge = top(step.scale) as i32;
                if edge < covered {
                    column(edge, covered, step.inks[2]);
                    covered = edge;
                }
                before = tall;
                last_z = step.z;
            }
        }
    }

    /// A band painted on the ground along `points`, `reach` metres to each side.
    fn ribbon(&self, c: &mut Framebuffer, points: &[(f32, f32)], reach: f32, ink: impl Fn(f32, f32) -> Rgb565) {
        const FINE: f32 = 3.0;
        let nearest = points.iter().map(|p| p.1).fold(f32::MAX, f32::min) - reach;
        let farthest = points.iter().map(|p| p.1).fold(f32::MIN, f32::max) + reach;
        if farthest < 1.0 - self.depth {
            return;
        }
        let rows = 0..i32::from(SIZE);
        let first = (self.place((0.0, farthest), 0.0).1.floor() as i32).max(self.horizon as i32 + 1).max(rows.start);
        let last = if nearest < 1.0 - self.depth { rows.end } else { (self.place((0.0, nearest), 0.0).1.ceil() as i32 + 1).min(rows.end) };
        let mut cover = [0f32; SIZE as usize];
        for y in first..last {
            let Some(row) = c.row_mut(y) else { continue };
            let (mut left, mut right) = (row.len(), 0);
            for part in 0..FINE as i32 {
                let at = y as f32 + (part as f32 + 0.5) / FINE;
                if at <= self.horizon + 0.3 {
                    continue;
                }
                let z = self.distance(at);
                let scale = self.focal / z;
                let mut spans = [(0f32, 0f32); 20];
                let mut count = 0;
                for pair in points.windows(2) {
                    if let Some((from, to)) = across(pair[0], pair[1], reach, z - self.depth) {
                        if count < spans.len() {
                            let limit = row.len() as f32;
                            spans[count] = ((self.centre + from * scale).clamp(0.0, limit), (self.centre + to * scale).clamp(0.0, limit));
                            count += 1;
                        }
                    }
                }
                let spans = &mut spans[..count];
                spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut done = 0f32;
                for &(from, to) in spans.iter() {
                    let from = from.max(done);
                    if to <= from {
                        continue;
                    }
                    done = to;
                    let (a, b) = (from as usize, (to.ceil() as usize).min(row.len()));
                    (left, right) = (left.min(a), right.max(b));
                    for (x, cover) in cover[a..b].iter_mut().enumerate() {
                        let x = (a + x) as f32;
                        *cover += (to.min(x + 1.0) - from.max(x)) / FINE;
                    }
                }
            }
            if left >= right {
                continue;
            }
            let middle = y as f32 + 0.5;
            let ink = ink(self.distance(middle.max(self.horizon + 0.5)) - self.depth, middle);
            for (pixel, cover) in row[left..right].iter_mut().zip(&mut cover[left..right]) {
                let alpha = (std::mem::take(cover).min(1.0) * 256.0) as u32;
                *pixel = if alpha >= 255 { ink } else { blend(ink, *pixel, alpha) };
            }
        }
    }

    /// The blue ribbon to follow, and the light marks that run along it.
    fn route(&self, c: &mut Framebuffer, points: &[(f32, f32)], (edge, inner): (f32, f32), nav: Navigation) {
        let hazy = |ink: Rgb565| move |ahead: f32, y: f32| blend(self.far, ink, (self.haze(ahead, y) * 0.4 * 256.0) as u32);
        self.ribbon(c, points, edge, hazy(ROUTE_EDGE));
        self.ribbon(c, points, inner, hazy(ROUTE_INK));
        // Counted from the turn, so that they lie still on the road.
        let mut next = (nav.meters as f32 - self.travelled).rem_euclid(16.0) + 8.0;
        let size = inner * 0.6;
        let mut passed = 0.0;
        for pair in ahead_of_rider(points).windows(2) {
            let (dx, dy) = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
            let length = dx.hypot(dy);
            while next < passed + length && next < 260.0 {
                let (ux, uy, t) = (dx / length, dy / length, next - passed);
                let (x, y) = (pair[0].0 + ux * t, pair[0].1 + uy * t);
                let arm = |side: f32| (x - ux * size - uy * size * side, y - uy * size + ux * size * side);
                self.ribbon(c, &[arm(-1.0), (x + ux * size * 0.4, y + uy * size * 0.4), arm(1.0)], 0.65, hazy(CHEVRON));
                next += 16.0;
            }
            passed += length;
        }
    }

    /// A road sign with the turn on it, standing where to turn.
    fn gate(&self, c: &mut Framebuffer, points: &[(f32, f32)], state: &DisplayState, nav: Navigation) {
        let left = nav.meters as f32 - self.travelled;
        if !nav.has(GUIDANCE) || matches!(nav.maneuver, Maneuver::Straight | Maneuver::Arrived) || !(4.0..330.0).contains(&left) {
            return;
        }
        let Some(turn) = along(&ahead_of_rider(points), left).filter(|turn| turn.1 > 2.0) else { return };
        let (x, y) = self.place(turn, 0.0);
        let r = (8.5 * self.focal / (turn.1 + self.depth) / K).clamp(13.0, 30.0) * K;
        let middle = y - 1.75 * r;
        layer(c).capsule((x, y - 1.0), (x, middle), 1.3 * K, 1.3 * K, WHITE, 1.0);
        let square = |c: &mut Framebuffer, r: f32, round: f32, ink| {
            plate(c, ((x - r).round() as i32, (middle - r).round() as i32), ((x + r).round() as i32, (middle + r).round() as i32), round, ink, 1.0);
        };
        square(c, r + 2.0 * K, r * 0.42, WHITE);
        square(c, r, r * 0.36, GATE);
        turn_arrow(c, turn_code(state.waze.as_deref(), nav), 0, x, middle, r * 0.62);
    }
}

/// Where a line across the road, `ahead` metres from the rider, runs through the band from `a` to `b`.
fn across(a: (f32, f32), b: (f32, f32), reach: f32, ahead: f32) -> Option<(f32, f32)> {
    let (mut from, mut to) = (f32::MAX, f32::MIN);
    for end in [a, b] {
        let half = reach * reach - (ahead - end.1).powi(2);
        if half > 0.0 {
            let half = half.sqrt();
            (from, to) = (from.min(end.0 - half), to.max(end.0 + half));
        }
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx.hypot(dy);
    if length > 0.01 {
        let (ux, uy, up) = (dx / length, dy / length, ahead - a.1);
        // Between the ends, and within `reach` of the middle line: each allows a range of x.
        let range = |slope: f32, rest: f32, low: f32, high: f32| {
            if slope.abs() < 1e-4 {
                return if (low..=high).contains(&rest) { (f32::MIN, f32::MAX) } else { (1.0, 0.0) };
            }
            let (p, q) = ((low - rest) / slope, (high - rest) / slope);
            (p.min(q), p.max(q))
        };
        let (p, q) = (range(ux, up * uy, 0.0, length), range(-uy, up * ux, -reach, reach));
        let (low, high) = (p.0.max(q.0), p.1.min(q.1));
        if low <= high {
            (from, to) = (from.min(a.0 + low), to.max(a.0 + high));
        }
    }
    (from < to).then_some((from, to))
}

/// The route from the point nearest to the rider on.
fn ahead_of_rider(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut best = (f32::MAX, 0, (0.0, 0.0));
    for (i, pair) in points.windows(2).enumerate() {
        let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
        let (dx, dy) = (bx - ax, by - ay);
        let t = (-(ax * dx + ay * dy) / (dx * dx + dy * dy).max(1e-3)).clamp(0.0, 1.0);
        let near = (ax + dx * t, ay + dy * t);
        let far = near.0.hypot(near.1);
        if far < best.0 {
            best = (far, i, near);
        }
    }
    let mut rest = vec![best.2];
    rest.extend(points.iter().skip(best.1 + 1));
    rest
}

fn along(points: &[(f32, f32)], mut metres: f32) -> Option<(f32, f32)> {
    for pair in points.windows(2) {
        let (dx, dy) = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
        let length = dx.hypot(dy);
        if metres <= length {
            let t = metres / length.max(1e-3);
            return Some((pair[0].0 + dx * t, pair[0].1 + dy * t));
        }
        metres -= length;
    }
    None
}

/// Draws the vehicle with its wheels at `(x, y)`.
fn draw_vehicle(c: &mut Framebuffer, vehicle: Vehicle, pose: usize, x: f32, y: f32) {
    let head = (vehicle as usize * 4 + pose) * 12;
    let number = |at: usize| usize::from(u16::from_le_bytes([VEHICLES[at], VEHICLES[at + 1]]));
    let (width, height) = (number(head), number(head + 2));
    let left = x as i32 - number(head + 4) as i32;
    let top = y as i32 - number(head + 6) as i32;
    let start = number(head + 8) | number(head + 10) << 16;
    let (inks, covers) = VEHICLES[start..].split_at(width * height * 2);
    for row in 0..height {
        let Some(pixels) = c.row_mut(top + row as i32) else { continue };
        for col in 0..width {
            let at = row * width + col;
            let cover = u32::from(covers[at]);
            if cover == 0 {
                continue;
            }
            if let Some(pixel) = pixels.get_mut((left + col as i32) as usize) {
                *pixel = blend(color(u16::from_le_bytes([inks[at * 2], inks[at * 2 + 1]])), *pixel, cover + (cover >> 7));
            }
        }
    }
}

/// Whether there is anything to show on the road. Otherwise the turn display or a message.
pub(crate) fn shows(state: &DisplayState) -> bool {
    state.update == crate::screen::Update::Idle
        && state.passkey.is_none()
        && state.navigation.is_some_and(|nav| {
            (nav.has(GUIDANCE | SPEED | LIMIT | CAMERA | HAZARD) || nav.pose.is_some()) && nav.maneuver != Maneuver::Arrived
        })
}

fn real(nav: Navigation, map: Option<&MapTexture>) -> Option<(&MapTexture, MapPose)> {
    map.zip(nav.pose).filter(|(map, pose)| map.id() == pose.id)
}

/// The way ahead in metres from the rider. Without the map a guess from the turn is better than none.
fn way(nav: Navigation, on_map: bool, travelled: f32) -> Vec<(f32, f32)> {
    let route = if on_map || !nav.has(GUIDANCE) { nav.route } else { route_for(nav) };
    let points: Vec<_> = route.points().map(|(x, y)| (x, y - travelled)).collect();
    // Far behind the rider nothing is seen, and a route that starts there only costs time.
    let first = points.windows(2).position(|pair| pair[1].1 > BEHIND).unwrap_or(0);
    points[first..].to_vec()
}

/// The 3D view: the road from just behind the rider.
pub(crate) fn paint(c: &mut Framebuffer, state: &DisplayState, map: Option<&MapTexture>) {
    let nav = state.navigation.unwrap_or_default();
    let (horizon, rider) = (72.0, 206.4);
    let road = Road::new((horizon, rider), 6.0 * K, 46.0, state, GLOW);
    let map = real(nav, map);
    let points = way(nav, map.is_some(), road.travelled);
    road.sky_and_ground(c, nav, map);
    road.route(c, &points, (6.5, 4.5), nav);
    if let Some((map, pose)) = map {
        road.houses(c, map, pose);
    }
    road.gate(c, &points, state, nav);
    let near = nav.has(GUIDANCE) && nav.meters as f32 - road.travelled <= 70.0;
    let pose = match nav.maneuver {
        Maneuver::Left | Maneuver::UTurnLeft if near => 1,
        Maneuver::Right | Maneuver::UTurnRight if near => 2,
        _ => 0,
    };
    draw_vehicle(c, state.vehicle, pose, road.centre, rider);

    overlay(c, state, nav);
}

/// Over the road: the turn above, the signs at the sides.
fn overlay(c: &mut Framebuffer, state: &DisplayState, nav: Navigation) {
    let waze = state.waze.as_deref();
    if nav.has(GUIDANCE) {
        let street = waze.map(|w| w.next_street.as_str()).filter(|street| !street.is_empty());
        let distance = metres(nav.meters);
        let wide = 32 + text::width(Face::Large, &distance);
        let left = MIDDLE - wide / 2;
        plate(c, (62, 8), (178, if street.is_some() { 55 } else { 44 }), 15.0, PANEL, 0.93);
        let y = if street.is_some() { 24 } else { 27 };
        turn_arrow(c, turn_code(waze, nav), waze.map_or(0, |w| w.roundabout_exit), (left + 12) as f32, y as f32 + 1.0, 12.0);
        text::draw(c, Face::Large, &distance, left + 32, y, WHITE);
        if let Some(street) = street {
            text::centered(c, Face::Small, &text::fit(Face::Small, street, 108), MIDDLE, 45, ROUTE);
        }
    }
    if !state.waydial {
        paint_no_map(c, if nav.has(GUIDANCE) { 224 } else { 20 });
    }
    if nav.has(LIMIT) {
        limit_sign(c, 42, 94, nav.speed_limit, 34.0);
    }
    speed_dial(c, nav, 58, 171, 35.0);
    let Signs { main, small } = Signs::of(state, nav);
    let (side, next) = if main.is_some() { (main, small) } else { (small, None) };
    if let Some(ahead) = side {
        ahead.icon(c, 198, 94, if ahead.major() { 34.0 } else { 25.0 });
        let y = if ahead.major() { 143 } else { 134 };
        if let Some(distance) = ahead.distance() {
            let half = text::width(Face::Medium, &distance) / 2 + 8;
            plate(c, (197 - half, y - 12), (197 + half, y + 12), 12.0, PANEL, 0.93);
            text::centered(c, Face::Medium, &distance, 197, y, WHITE);
        }
    }
    if let Some(next) = next {
        let distance = next.distance().unwrap_or_default();
        plate(c, (149, 166), (181 + text::width(Face::Small, &distance), 192), 13.0, PANEL, 0.93);
        next.icon(c, 162, 179, 11.0);
        text::draw(c, Face::Small, &distance, 176, 179, WHITE);
    }
    speeding_rim(c, nav);
}

/// The map view: more of the streets around, from higher up.
pub(crate) fn paint_map(c: &mut Framebuffer, state: &DisplayState, nav: Navigation, map: &MapTexture) {
    let Some(map) = real(nav, Some(map)) else { return };
    let (horizon, rider) = (-72.0, 158.4);
    let road = Road::new((horizon, rider), 2.35 * K, 89.0, state, DUSK);
    road.sky_and_ground(c, nav, Some(map));
    let points = way(nav, true, road.travelled);
    road.route(c, &points, (7.5, 5.5), nav);
    draw_vehicle(c, state.vehicle, SMALL, road.centre, rider + 8.0 * K);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_band_is_cut_where_the_line_crosses_it() {
        // Straight ahead: as wide as the band. Across: only while the line is within it.
        assert_eq!(across((0.0, 0.0), (0.0, 100.0), 4.0, 50.0), Some((-4.0, 4.0)));
        let (from, to) = across((0.0, 100.0), (60.0, 100.0), 4.0, 102.0).unwrap();
        assert!(from < -3.0 && from > -4.0 && to > 63.0 && to < 64.0);
        assert_eq!(across((0.0, 100.0), (60.0, 100.0), 4.0, 105.0), None);
        let (from, to) = across((0.0, 0.0), (50.0, 50.0), 1.0, 25.0).unwrap();
        assert!((from - (25.0 - 2f32.sqrt())).abs() < 0.01 && (to - (25.0 + 2f32.sqrt())).abs() < 0.01);
    }

    #[test]
    fn finds_the_turn_along_the_way() {
        let way = ahead_of_rider(&[(0.0, -25.0), (0.0, 60.0), (80.0, 60.0)]);
        assert!(way.len() == 3 && way[0].1.abs() < 0.01);
        let near = |metres, x: f32, y: f32| along(&way, metres).is_some_and(|p| (p.0 - x).hypot(p.1 - y) < 0.01);
        assert!(near(59.0, 0.0, 59.0) && near(90.0, 30.0, 60.0) && along(&way, 500.0).is_none());
    }

    #[test]
    fn has_every_vehicle_in_every_pose() {
        let mut seen = vec![];
        for vehicle in [Vehicle::Motorcycle, Vehicle::Car, Vehicle::Taxi] {
            for pose in 0..=SMALL {
                let mut c = Framebuffer::default();
                c.pixels.fill(BLACK);
                draw_vehicle(&mut c, vehicle, pose, 120.0, 150.0);
                assert!(c.pixels.iter().filter(|p| **p != BLACK).count() > 600, "{vehicle:?} {pose}");
                assert!(!seen.contains(&c.pixels));
                seen.push(c.pixels);
            }
        }
    }
}
