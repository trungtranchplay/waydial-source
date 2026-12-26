//! The two plain views: the full-screen map and the turn display.
use crate::hlp::{camera, Alert, Waze};
use crate::map::MapTexture;
use crate::navigation::{Maneuver, Navigation, CAMERA, GUIDANCE, HAZARD, LIMIT, SPEED, WARNING};
use crate::settings::View;
use crate::screen::{badge, blend, color, draw_map, DisplayState, Framebuffer, MapLayer, FULL, SIZE};
use crate::text::{self, Face};
use embedded_graphics::{pixelcolor::Rgb565, prelude::RgbColor};
use std::f32::consts::{FRAC_PI_2, PI};

const BLACK: Rgb565 = Rgb565::BLACK;
const WHITE: Rgb565 = Rgb565::WHITE;
const MUTED: Rgb565 = color(0x9d14);
const PANEL: Rgb565 = color(0x18e5);
const RIM: Rgb565 = color(0x4a8b);
/// The red of the standard Vietnamese signs.
const SIGN_RED: Rgb565 = Rgb565::new(31, 0, 0);
const RED: Rgb565 = color(0xe945);
const AMBER: Rgb565 = color(0xfe07);
const ROUTE: Rgb565 = color(0x3e1f);
const MIDDLE: i32 = 120;

/// The map with speed and alerts, or the turn display while there is no map to show.
pub fn paint_map(c: &mut Framebuffer, state: &DisplayState, nav: Navigation, map: Option<&MapTexture>) {
    let Some(map) = map.filter(|map| nav.pose.is_some_and(|pose| pose.id == map.id())) else {
        paint_turn(c, state, nav);
        if !state.waydial && Signs::of(state, nav).small.is_none() {
            paint_no_map(c, 221);
        }
        return;
    };
    draw_map(c, nav, f32::from(state.travelled_dm) / 10.0, Some(map), FULL);
    shade_edge(c);
    speed_dial(c, nav, 62, 172, 41.0);
    if nav.has(LIMIT) {
        limit_sign(c, 44, 95, nav.speed_limit, 34.0);
    }
    let signs = Signs::of(state, nav);
    match (&signs.main, &signs.small) {
        (Some(_), Some(small)) => small_alert(c, small, 150, 196, 15.0, Face::Small, 36, true),
        (None, Some(small)) => {
            small.icon(c, 196, 96, 21.0);
            let distance = small.distance().unwrap_or_default();
            let named = small.sign == 0;
            card(c, (156, 121), (226, if named { 157 } else { 143 }), PANEL);
            text::centered(c, Face::Medium, &distance, 191, 132, WHITE);
            if named {
                text::centered(c, Face::Small, &text::fit(Face::Small, &small.label, 72), 191, 148, AMBER);
            }
        }
        _ => {}
    }
    if let Some(ahead) = &signs.main {
        // On the right, so the road ahead stays in sight.
        ahead.icon(c, 191, 88, 38.0);
        let distance = ahead.distance();
        // The signs explain themselves; the rest keep their name.
        let named = ahead.sign == 0 || distance.is_none();
        card(c, (143, 130), (229, if named && distance.is_some() { 174 } else { 160 }), PANEL);
        if let Some(distance) = &distance {
            text::centered(c, Face::Large, distance, 186, 145, WHITE);
        }
        if named {
            let y = if distance.is_some() { 163 } else { 145 };
            text::centered(c, Face::Small, &text::fit(Face::Small, &ahead.label, 80), 184, y, AMBER);
        }
    }
    speeding_rim(c, nav);
}

/// Tells the rider why the map is gone: the phone has closed WayDial.
pub(crate) fn paint_no_map(c: &mut Framebuffer, y: i32) {
    card(c, (77, y - 8), (163, y + 8), PANEL);
    text::centered(c, Face::Small, "Mở WayDial", MIDDLE, y, WHITE);
}

/// A small sign with its distance, on a plate over the map.
fn small_alert(c: &mut Framebuffer, a: &Ahead, x: i32, y: i32, radius: f32, face: Face, gap: i32, on_map: bool) {
    let distance = a.distance().unwrap_or_default();
    let half = text::width(face, &distance) / 2;
    let reach = radius as i32 + 2;
    if on_map {
        card(c, (x - reach, y - reach), (x + gap + half + 5, y + reach), PANEL);
    }
    a.icon(c, x, y, radius);
    text::centered(c, face, &distance, x + gap, y, WHITE);
}

pub(crate) fn bike_signs(c: &mut Framebuffer, state: &DisplayState, nav: Navigation) {
    if nav.has(LIMIT) {
        limit_sign(c, 53, 64, nav.speed_limit, 34.0);
    }
    let signs = Signs::of(state, nav);
    // Alone, a small sign takes the large one's place at the side.
    let (side, below) = if signs.main.is_some() { (&signs.main, &signs.small) } else { (&signs.small, &None) };
    if let Some(ahead) = side {
        let radius = if ahead.major() { 34.0 } else { 21.0 };
        let (x, y) = if ahead.major() { (42, 135) } else { (48, 124) };
        ahead.icon(c, x, y, radius);
        if let Some(distance) = ahead.distance() {
            let y = y + radius as i32 + 15;
            card(c, (28, y - 12), (88, y + 12), BLACK);
            text::centered(c, Face::Medium, &distance, 58, y, WHITE);
        }
    }
    if let Some(next) = below {
        small_alert(c, next, 140, 211, 12.0, Face::Small, 32, true);
    }
}

/// Over a view without a route: a camera, limit or prohibition close by takes the whole screen,
/// anything else a plate at the bottom.
pub(crate) fn warn_over(c: &mut Framebuffer, state: &DisplayState) {
    let Some(nav) = state.navigation else { return };
    let signs = Signs::of(state, nav);
    match (&signs.main, &signs.small) {
        (Some(main), _) if !main.zone && main.meters <= 500 => {
            for pixel in &mut c.pixels {
                *pixel = blend(BLACK, *pixel, 236);
            }
            let x = if nav.has(LIMIT) {
                limit_sign(c, 66, 104, nav.speed_limit, 42.0);
                163
            } else {
                MIDDLE
            };
            main.icon(c, x, 104, 49.0);
            match main.distance() {
                Some(distance) => text::centered(c, Face::Huge, &distance, MIDDLE, 183, WHITE),
                None => text::centered(c, Face::Medium, &text::fit(Face::Medium, &main.label, 190), MIDDLE, 183, WHITE),
            }
        }
        (Some(next), _) | (None, Some(next)) => small_alert(c, next, 103, 222, 11.0, Face::Small, 34, true),
        _ => {}
    }
    speeding_rim(c, nav);
}

/// Turn, speed and alerts on black.
pub fn paint_turn(c: &mut Framebuffer, state: &DisplayState, nav: Navigation) {
    c.pixels.fill(BLACK);
    let waze = state.waze.as_deref();
    let Signs { main: ahead, small } = Signs::of(state, nav);
    let limit = nav.has(LIMIT);
    let ink = if nav.has(WARNING) { RED } else { WHITE };
    // The road signs lead: the limit on the left, the alert on the right. The turn is a strip on top.
    let guided = nav.has(GUIDANCE);
    let arrived = guided && nav.maneuver == Maneuver::Arrived;
    if arrived {
        turn_arrow(c, turn_code(waze, nav), 0, 120.0, 30.0, 17.0);
        text::centered(c, Face::Medium, "Đã đến nơi", MIDDLE, 60, WHITE);
    } else if guided {
        turn_arrow(c, turn_code(waze, nav), 0, 76.0, 36.0, 19.0);
        text::centered(c, Face::Large, &metres(nav.meters), 142, 36, WHITE);
        if let Some(street) = waze.map(|w| w.next_street.as_str()).filter(|s| !s.is_empty()) {
            text::centered(c, Face::Small, &text::fit(Face::Small, street, 184), MIDDLE, 64, ROUTE);
        }
    }
    let y = if guided { 121 } else { 90 };
    let y = if small.is_some() { y - 6 } else { y };
    if let Some(next) = &small {
        if next.sign == 0 {
            // Without a sign of its own it needs its name.
            next.icon(c, 74, 214, 12.0);
            let distance = next.distance().unwrap_or_default();
            let room = 92 - text::width(Face::Small, &distance) - 6;
            let line = format!("{} {distance}", text::fit(Face::Small, &next.label, room));
            text::centered(c, Face::Small, &line, 137, 214, WHITE);
        } else if guided {
            small_alert(c, next, 99, 214, 15.0, Face::Medium, 43, false);
        } else {
            small_alert(c, next, 84, 207, 20.0, Face::Large, 65, false);
        }
    }
    match (&ahead, limit) {
        (Some(ahead), _) => {
            let radius = if guided { 45.0 } else { 50.0 };
            let below = y + if guided { 60 } else { 67 };
            let step = if small.is_some() { 18 } else { 21 };
            if limit {
                limit_sign(c, 66, y, nav.speed_limit, radius);
                speed(c, nav, if guided { Face::Large } else { Face::Huge }, 72, below, below + step - 1 + if guided { 0 } else { 6 }, ink);
            } else {
                speed(c, nav, Face::Huge, 66, y, y + 28, ink);
            }
            ahead.icon(c, 174, y, radius);
            if let Some(distance) = ahead.distance() {
                text::centered(c, Face::Large, &distance, 166, below, WHITE);
            }
            text::centered(c, Face::Small, &text::fit(Face::Small, &ahead.label, 104), 154, below + step, AMBER);
        }
        (None, true) => {
            limit_sign(c, 72, y + 24, nav.speed_limit, 52.0);
            speed(c, nav, Face::Huge, 174, y + 18, y + 48, ink);
        }
        (None, false) => speed(c, nav, Face::Giant, MIDDLE, 136, 186, ink),
    }
    speeding_rim(c, nav);
}

/// Connected or not, but nothing to show yet.
/// The name of a view just chosen, and its place among the others.
pub fn paint_name(c: &mut Framebuffer, view: View) {
    card(c, (48, 92), (192, 148), PANEL);
    text::centered(c, Face::Medium, view.label(), MIDDLE, 112, WHITE);
    for index in 0..View::COUNT {
        let ink = if index == view as usize { ROUTE } else { RIM };
        layer(c).disc((MIDDLE as f32 + (index as f32 - (View::COUNT - 1) as f32 / 2.0) * 16.0, 134.0), 4.0, ink, 1.0);
    }
}

pub fn paint_waiting(c: &mut Framebuffer, connected: bool) {
    c.pixels.fill(BLACK);
    turn_arrow(c, 1, 0, 120.0, 78.0, 30.0);
    let (title, detail) = if connected {
        ("Đang chờ dữ liệu", "Mở Waze Mod trên điện thoại")
    } else {
        ("Chưa kết nối", "Bật Bluetooth và mở Waze Mod")
    };
    text::centered(c, Face::Medium, title, MIDDLE, 136, WHITE);
    text::centered(c, Face::Small, detail, MIDDLE, 160, MUTED);
}

/// An alert ahead, from Waze Mod or from WayDial's own road data.
struct Ahead {
    code: u8,
    sign: u8,
    kmh: u8,
    meters: u32,
    label: String,
    /// In force here rather than at a point ahead.
    zone: bool,
}

/// What the screen has room for: one large sign and one small one.
#[derive(Default)]
struct Signs {
    /// A camera, a speed limit or a prohibition.
    main: Option<Ahead>,
    /// The next of those, otherwise a danger, a direction or other advice.
    small: Option<Ahead>,
}

impl Signs {
    fn of(state: &DisplayState, nav: Navigation) -> Self {
        let waze = state.waze.as_deref();
        let mut list: Vec<Ahead> = waze.map(|w| w.alerts.iter().map(Ahead::from_waze).collect()).unwrap_or_default();
        if let Some(own) = Ahead::from_waydial(if waze.is_some() { state.own } else { Some(nav) }) {
            // Both may know the same sign; an unnamed danger is only worth adding when it is the only one.
            let known = |a: &Ahead| if own.sign == 0 { a.meters.abs_diff(own.meters) <= 60 } else {
                a.sign == own.sign && (own.zone || a.meters.abs_diff(own.meters) <= 60)
            };
            if !list.iter().any(known) {
                list.push(own);
            }
        }
        if let Some(zone) = waze.and_then(|w| w.no_passing.as_ref()).filter(|_| !list.iter().any(|a| a.sign == 8)) {
            list.push(Ahead { code: 9, sign: 8, kmh: 0, meters: zone.meters_left, label: "Vùng cấm vượt".into(), zone: true });
        }
        list.sort_by_key(|a| (!a.major(), a.zone, a.meters));
        let mut list = list.into_iter().peekable();
        let main = list.next_if(Ahead::major);
        Self { main, small: list.next() }
    }
}

impl Ahead {
    fn from_waze(alert: &Alert) -> Self {
        let sign = match alert.code {
            7 | 38 => 21,
            9 => 8,
            11 => 10,
            14 => 11,
            26 => 14,
            27 => 15,
            28 | 72 => 4,
            29 | 73 => 5,
            30 | 74 => 7,
            31 => 9,
            39 => 22,
            56 => 12,
            65 => 20,
            66 | 69 => 16,
            67 => 19,
            68 => 18,
            70 | 71 => 17,
            75 => 13,
            80 | 81 => 1,
            code if camera(code) => 6,
            _ => 0,
        };
        let meters = alert.meters.unwrap_or_default().into();
        Self { code: alert.code, sign, kmh: alert.kmh, meters, label: alert_name(alert), zone: false }
    }

    fn from_waydial(nav: Option<Navigation>) -> Option<Self> {
        let nav = nav.filter(|nav| nav.has(CAMERA | HAZARD))?;
        let sign = if nav.has(CAMERA) { 6 } else { nav.sign_type };
        let label = match sign {
            1 => "Người đi bộ",
            2 => "Cấm đỗ xe",
            3 => "Cấm dừng, đỗ",
            4 => "Cấm rẽ trái",
            5 => "Cấm rẽ phải",
            6 => "Camera",
            7 => "Cấm quay đầu",
            9 => "Cấm đi thẳng",
            10 => "Đường sắt",
            12 => "Gờ giảm tốc",
            13 => "Đèn giao thông",
            18 => "Cấm rẽ",
            _ => "Chú ý",
        };
        Some(Self { code: 0, sign, kmh: 0, meters: nav.sign_meters.into(), label: label.into(), zone: matches!(sign, 2 | 3) })
    }

    /// Cameras, speed limits and prohibitions are drawn large; everything else stays small.
    fn major(&self) -> bool {
        matches!(self.sign, 2..=9 | 14..=22) || matches!(self.code, 8 | 22)
    }

    fn distance(&self) -> Option<String> {
        (self.meters > 0).then(|| metres(self.meters))
    }

    fn icon(&self, c: &mut Framebuffer, x: i32, y: i32, radius: f32) {
        if self.sign == 6 {
            badge(c, x, y, 6, radius);
        } else if matches!(self.code, 8 | 22) && self.kmh > 0 {
            small_limit(c, x, y, self.kmh, self.code == 22, radius);
        } else {
            badge(c, x, y, self.sign, radius);
        }
    }
}

fn alert_name(alert: &Alert) -> String {
    let name = match alert.code {
        1 => "Cảnh sát",
        2 => "Camera tốc độ",
        3 => "Camera đèn đỏ",
        5 => "Tai nạn",
        6 => match alert.jam {
            1 => "Đông xe",
            4 => "Kẹt cứng",
            5 => "Đường đóng",
            _ => "Kẹt xe",
        },
        7 | 38 => "Đường đóng",
        8 => "Đổi giới hạn",
        9 => "Cấm vượt",
        10 => "Hết cấm vượt",
        11 => "Đường sắt",
        12 => "Trạm thu phí",
        13 => "Xe dừng đỗ",
        14 => "Công trường",
        15 => "Ổ gà",
        16 | 52 | 53 => "Thời tiết xấu",
        17 => "Làn bị chặn",
        18 => "Đoạn nguy hiểm",
        19 => "Lối ra cao tốc",
        20 | 21 => "Trạm dừng nghỉ",
        22 => "Hết hạn chế",
        23 => "Vào khu dân cư",
        24 => "Hết khu dân cư",
        25 => "Hết lệnh cấm",
        26 => "Cấm ô tô",
        27 => "Cấm xe máy",
        28 | 72 => "Cấm rẽ trái",
        29 | 73 => "Cấm rẽ phải",
        30 | 74 => "Cấm quay đầu",
        31 => "Cấm đi thẳng",
        32 => "Chỉ đi thẳng",
        33 => "Chỉ rẽ phải",
        34 => "Chỉ rẽ trái",
        35 => "Làn ô tô",
        36 => "Làn xe máy",
        37 => "Đường một chiều",
        39 | 65..=71 => "Cấm rẽ",
        40 => "Phạt nguội",
        41 => "Camera giả",
        42..=46 => "Camera",
        47 | 49 => "Động vật",
        48 => "Vật cản",
        50 => "Ngập nước",
        51 => "Sương mù",
        54 | 55 => "Đường trơn",
        56 => "Gờ giảm tốc",
        57 => "Trường học",
        58 => "Nhập làn",
        59 => "Cua gấp",
        60 => "Đường phân nhánh",
        61 => "Đèn bị hỏng",
        62 => "Có xe đạp",
        63 => "Xe ưu tiên",
        64 => "Chú ý an ninh",
        75 => "Đèn giao thông",
        76 | 77 => "Hẹp làn",
        78 => "Hẹp lề đường",
        79 => "Cầu hẹp",
        80 | 81 => "Người đi bộ",
        _ => "Chú ý",
    };
    name.into()
}

fn metres(meters: u32) -> String {
    if meters < 1000 {
        return format!("{meters} m");
    }
    let tenths = (meters + 50) / 100;
    if tenths >= 1000 {
        format!("{} km", tenths / 10)
    } else {
        format!("{},{} km", tenths / 10, tenths % 10)
    }
}

/// Waze Mod's exact turn; WayDial alone knows only the coarse one.
fn turn_code(waze: Option<&Waze>, nav: Navigation) -> u8 {
    match waze.map(|w| w.turn) {
        Some(code) if code != 0 => code,
        _ => match nav.maneuver {
            Maneuver::Straight => 1,
            Maneuver::Left => 2,
            Maneuver::Right => 3,
            Maneuver::Roundabout => 10,
            Maneuver::Arrived => 17,
            Maneuver::UTurnLeft => 8,
            Maneuver::UTurnRight => 9,
        },
    }
}

fn layer(c: &mut Framebuffer) -> MapLayer<'_> {
    MapLayer { pixels: &mut c.pixels }
}

/// The arrow for an HLP/1 turn code, within `r` pixels of its centre.
fn turn_arrow(c: &mut Framebuffer, code: u8, exit: u8, cx: f32, cy: f32, r: f32) {
    let mut ink = layer(c);
    let at = |x: f32, y: f32| (cx + x * r, cy + y * r);
    if code == 17 {
        // A place pin.
        ink.disc(at(0.0, -0.3), 0.62 * r, ROUTE, 1.0);
        ink.triangles(&[[at(-0.55, -0.02), at(0.55, -0.02), at(0.0, 0.95)]], ROUTE);
        ink.disc(at(0.0, -0.3), 0.26 * r, WHITE, 1.0);
        return;
    }
    let arc = |radius: f32, from: f32, to: f32| {
        (0..=16).map(move |i| {
            let angle = from + (to - from) * i as f32 / 16.0;
            (radius * angle.cos(), -radius * angle.sin())
        })
    };
    if matches!(code, 10..=12 | 19 | 20) {
        // Traffic circles counterclockwise from the bottom; angles as on paper.
        let out = match code {
            11 => PI,
            12 => 0.0,
            20 => PI + 0.95,
            _ => FRAC_PI_2,
        };
        let ring: Vec<_> = arc(0.5, 0.0, 2.0 * PI).collect();
        stroke(&mut ink, &ring, at, 0.09 * r, RIM);
        let mut path = vec![(0.0, 1.0)];
        path.extend(arc(0.5, -FRAC_PI_2, out));
        path.push((0.78 * out.cos(), -0.78 * out.sin()));
        stroke(&mut ink, &path, at, 0.12 * r, WHITE);
        head(&mut ink, &path, at, r * 0.8);
        if exit > 0 {
            text::centered(c, Face::Medium, &exit.to_string(), cx as i32, cy as i32, WHITE);
        }
        return;
    }
    let mirrored = matches!(code, 3 | 5 | 7 | 9 | 14 | 16);
    let mut path: Vec<(f32, f32)> = match code {
        2 | 3 => vec![(0.4, 0.95), (0.4, -0.25), (-0.4, -0.25)],
        4 | 5 | 13..=16 => vec![(0.25, 0.95), (0.25, 0.2), (-0.3, -0.4)],
        6 | 7 => vec![(0.45, 0.95), (0.45, -0.6), (-0.3, 0.1)],
        8 | 9 => {
            let mut bend = vec![(0.42, 0.95)];
            bend.extend(arc(0.42, 0.0, PI).map(|(x, y)| (x, y - 0.25)));
            bend.push((-0.42, 0.2));
            bend
        }
        _ => vec![(0.0, 0.95), (0.0, -0.4)],
    };
    if mirrored {
        path.iter_mut().for_each(|p| p.0 = -p.0);
    }
    stroke(&mut ink, &path, at, 0.16 * r, WHITE);
    head(&mut ink, &path, at, r);
}

fn stroke(
    ink: &mut MapLayer,
    path: &[(f32, f32)],
    at: impl Fn(f32, f32) -> (f32, f32),
    radius: f32,
    color: Rgb565,
) {
    for pair in path.windows(2) {
        ink.capsule(at(pair[0].0, pair[0].1), at(pair[1].0, pair[1].1), radius, radius, color, 1.0);
    }
}

/// An arrowhead that carries on where the path ends.
fn head(ink: &mut MapLayer, path: &[(f32, f32)], at: impl Fn(f32, f32) -> (f32, f32), size: f32) {
    let [.., before, end] = path else { return };
    let (dx, dy) = (end.0 - before.0, end.1 - before.1);
    let length = dx.hypot(dy).max(1e-3);
    let (dx, dy) = (dx / length, dy / length);
    let (x, y) = at(end.0, end.1);
    let (long, half) = (0.55 * size, 0.42 * size);
    ink.triangles(
        &[[(x + dx * long, y + dy * long), (x - dy * half, y + dx * half), (x + dy * half, y - dx * half)]],
        WHITE,
    );
}

fn speed(c: &mut Framebuffer, nav: Navigation, face: Face, x: i32, y: i32, unit_y: i32, ink: Rgb565) {
    text::centered(c, face, &speed_text(nav), x, y, ink);
    text::centered(c, Face::Small, "km/h", x, unit_y, MUTED);
}

pub(crate) fn speed_text(nav: Navigation) -> String {
    if nav.has(SPEED) { ((nav.speed_tenths + 5) / 10).to_string() } else { "--".into() }
}

/// Waze's round speedometer.
fn speed_dial(c: &mut Framebuffer, nav: Navigation, x: i32, y: i32, radius: f32) {
    let over = nav.has(WARNING);
    let centre = (x as f32 + 0.5, y as f32 + 0.5);
    let mut ink = layer(c);
    ink.disc((centre.0, centre.1 + 2.0), radius + 1.0, BLACK, 0.35);
    ink.disc(centre, radius, if over { WHITE } else { RIM }, 1.0);
    ink.disc(centre, radius - 3.0, if over { RED } else { PANEL }, 1.0);
    let value = speed_text(nav);
    let face = if value.len() > 2 { Face::Large } else { Face::Huge };
    text::centered(c, face, &value, x, y - 6, WHITE);
    text::centered(c, Face::Small, "km/h", x, y + 23, if over { WHITE } else { MUTED });
}

pub(crate) fn limit_sign(c: &mut Framebuffer, x: i32, y: i32, limit: u8, radius: f32) {
    let centre = (x as f32 + 0.5, y as f32 + 0.5);
    let mut ink = layer(c);
    ink.disc(centre, radius, WHITE, 1.0);
    ink.disc(centre, radius - 1.0, SIGN_RED, 1.0);
    ink.disc(centre, radius * 0.77, WHITE, 1.0);
    limit_text(c, x, y, limit, radius);
}

fn limit_text(c: &mut Framebuffer, x: i32, y: i32, limit: u8, radius: f32) {
    let value = limit.to_string();
    let room = (radius * 1.38) as i32;
    let face = [Face::Huge, Face::Large, Face::Medium].into_iter().find(|f| text::width(*f, &value) <= room).unwrap_or(Face::Small);
    text::centered(c, face, &value, x, y, BLACK);
}

/// A coming limit; the end of one has a grey rim.
fn small_limit(c: &mut Framebuffer, x: i32, y: i32, limit: u8, ends: bool, radius: f32) {
    let centre = (x as f32 + 0.5, y as f32 + 0.5);
    let mut ink = layer(c);
    ink.disc(centre, radius, if ends { MUTED } else { SIGN_RED }, 1.0);
    ink.disc(centre, radius * 0.77, WHITE, 1.0);
    limit_text(c, x, y, limit, radius);
}

fn card(c: &mut Framebuffer, (left, top): (i32, i32), (right, bottom): (i32, i32), fill: Rgb565) {
    let radius = (bottom - top) as f32 / 2.0;
    let y = (top + bottom) as f32 / 2.0;
    let (a, b) = ((left as f32 + radius, y), (right as f32 - radius, y));
    let mut ink = layer(c);
    ink.capsule((a.0, a.1 + 2.0), (b.0, b.1 + 2.0), radius + 1.0, radius + 1.0, BLACK, 0.35);
    ink.capsule(a, b, radius, radius, fill, 1.0);
}

/// Rounds the map off softly at the edge of the glass.
fn shade_edge(c: &mut Framebuffer) {
    let size = i32::from(SIZE);
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (2 * x + 1 - size, 2 * y + 1 - size);
            let far = dx * dx + dy * dy;
            // Doubled distances: the shade runs from 106 to 120 px.
            if far > 212 * 212 {
                let left = ((240 * 240 - far) * 256 / (240 * 240 - 212 * 212)).clamp(0, 256);
                let pixel = &mut c.pixels[(y * size + x) as usize];
                *pixel = blend(*pixel, BLACK, left as u32);
            }
        }
    }
}

fn speeding_rim(c: &mut Framebuffer, nav: Navigation) {
    if !nav.has(WARNING) {
        return;
    }
    let size = i32::from(SIZE);
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = ((2 * x + 1 - size) as f32 / 2.0, (2 * y + 1 - size) as f32 / 2.0);
            let far = dx * dx + dy * dy;
            if far > 113.0 * 113.0 {
                let cover = (far.sqrt() - 114.0).clamp(0.0, 1.0);
                let pixel = &mut c.pixels[(y * size + x) as usize];
                *pixel = blend(RED, *pixel, (cover * 256.0) as u32);
            }
        }
    }
}

impl Waze {
    /// The nearest camera, otherwise whatever is nearest.
    pub fn main_alert(&self) -> Option<&Alert> {
        self.alerts.iter().find(|a| camera(a.code)).or(self.alerts.first())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::{MapPose, RouteShape};
    use crate::screen::paint;
    use crate::settings::View;
    use std::sync::Arc;

    #[test]
    #[ignore]
    fn recorded_layouts() {
        let Ok(maps) = std::env::var("WAYDIAL_MAPS") else { return };
        let path = std::fs::read_dir(maps).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "nav")).nth(1).unwrap();
        let mut nav = Navigation::decode(&std::fs::read(&path).unwrap()).unwrap();
        let map = MapTexture::decode(nav.pose.unwrap().id, &std::fs::read(path.with_extension("map")).unwrap(), &mut Default::default()).unwrap();
        nav.flags = GUIDANCE | SPEED | LIMIT | CAMERA;
        (nav.speed_tenths, nav.speed_limit, nav.sign_type, nav.sign_meters, nav.maneuver, nav.meters) = (470, 50, 6, 300, Maneuver::Left, 350);
        nav.route = RouteShape::from_meters(&[(0.0, -25.0), (0.0, 130.0), (-90.0, 140.0)]);
        let mut canvas = Framebuffer::default();
        assert!(crate::scene::Frames::default().paint(Default::default(), 3, &mut canvas));
        let state = DisplayState { connected: true, navigation: Some(nav), waydial: true, view: View::Bike, ..Default::default() };
        paint(&mut canvas, state, true, Some(&map));
        crate::screen::write_ppm(&canvas, &format!("{}/view-bike.ppm", std::env::var("WAYDIAL_PREVIEW").unwrap()));
        let waze = |list| Waze { turn: 2, next_street: "Khuất Duy Tiến".into(), alerts: alerts(list), ..Default::default() };
        let quiet = Navigation { flags: GUIDANCE | SPEED | LIMIT, sign_type: 0, sign_meters: 0, ..nav };
        let free = Navigation { flags: SPEED | LIMIT, ..quiet };
        show("p-map", View::Map, Some(quiet), waze(&[(56, 40, 0), (2, 300, 0)]), Some(&map));
        show("p-maps", View::Map, Some(quiet), waze(&[(14, 120, 0)]), Some(&map));
        show("p-turn", View::Turn, Some(quiet), waze(&[(56, 40, 0), (30, 60, 0), (2, 300, 0)]), None);
        show("p-cam", View::Turn, Some(quiet), waze(&[(5, 80, 0), (2, 300, 0)]), None);
        show("p-small", View::Turn, Some(quiet), waze(&[(75, 90, 0)]), None);
        show("p-free", View::Turn, Some(free), waze(&[(80, 50, 0), (68, 150, 0)]), None);
        show("p-lone", View::Turn, Some(free), waze(&[(5, 400, 0)]), None);
        use crate::scene::Vehicle::{Car, Motorcycle, Taxi};
        for (name, vehicle, frame, list, over) in [
            ("v1", Motorcycle, 3, &[(2, 300, 0)][..], 0), ("v2", Car, 3, &[(2, 300, 0)][..], 0), ("v3", Taxi, 3, &[(2, 300, 0)][..], 0),
            ("v4", Car, 20, &[(30, 60, 0), (2, 300, 0)][..], 0), ("v5", Taxi, 36, &[(11, 80, 0)][..], WARNING), ("v6", Taxi, 52, &[][..], 0)] {
            let mut canvas = Framebuffer::default();
            assert!(crate::scene::Frames::default().paint(vehicle, frame, &mut canvas));
            let nav = Navigation { flags: quiet.flags | over, speed_tenths: if over > 0 { 670 } else { 470 }, maneuver: [Maneuver::Straight, Maneuver::Left, Maneuver::Right, Maneuver::Roundabout][frame / 16], ..quiet };
            paint(&mut canvas, DisplayState { connected: true, waydial: true, navigation: Some(nav), waze: Some(Arc::new(waze(list))), view: View::Bike, ..Default::default() }, true, Some(&map));
            crate::screen::write_ppm(&canvas, &format!("{}/view-{name}.ppm", std::env::var("WAYDIAL_PREVIEW").unwrap()));
        }
        for (name, list) in [("p-bike", &[(11, 80, 0), (2, 300, 0)][..]), ("p-bikes", &[(75, 90, 0)][..])] {
            let mut canvas = Framebuffer::default();
            assert!(crate::scene::Frames::default().paint(Default::default(), 3, &mut canvas));
            paint(&mut canvas, DisplayState { connected: true, waydial: true, navigation: Some(quiet), waze: Some(Arc::new(waze(list))), view: View::Bike, ..Default::default() }, true, Some(&map));
            crate::screen::write_ppm(&canvas, &format!("{}/view-{name}.ppm", std::env::var("WAYDIAL_PREVIEW").unwrap()));
        }
        let mut canvas = Framebuffer::default();
        for (i, id) in [14u8, 15, 16, 17, 18, 19, 20, 21, 22].into_iter().enumerate() {
            badge(&mut canvas, 60 + 60 * (i % 3) as i32, 60 + 60 * (i / 3) as i32, id, 27.0);
        }
        crate::screen::write_ppm(&canvas, &format!("{}/view-p-signs.ppm", std::env::var("WAYDIAL_PREVIEW").unwrap()));
        let mut canvas = Framebuffer::default();
        for (i, id) in [4u8, 5, 7, 8, 9, 3, 2, 1, 10, 11, 12, 13, 0, 6].into_iter().enumerate() {
            let i = i + usize::from(i > 11);
            badge(&mut canvas, 54 + 44 * (i % 4) as i32, 54 + 44 * (i / 4) as i32, id, 20.0);
        }
        crate::screen::write_ppm(&canvas, &format!("{}/view-q-signs.ppm", std::env::var("WAYDIAL_PREVIEW").unwrap()));
        show("m-map", View::Map, Some(nav), waze(&[(2, 300, 0)]), Some(&map));
        show("m-map2", View::Map, Some(Navigation { flags: GUIDANCE | SPEED | LIMIT | HAZARD | WARNING, sign_type: 0, speed_tenths: 670, ..nav }), waze(&[(56, 120, 0)]), Some(&map));
        show("m-turn", View::Turn, Some(nav), waze(&[(2, 300, 0)]), None);
        show("m-quiet", View::Turn, Some(Navigation { flags: GUIDANCE | SPEED | LIMIT, sign_type: 0, ..nav }), waze(&[]), None);
        show("m-free", View::Turn, Some(Navigation { flags: SPEED | LIMIT | CAMERA | WARNING, speed_tenths: 670, ..nav }), waze(&[(2, 300, 0)]), None);
        show("m-sign", View::Turn, Some(Navigation { flags: GUIDANCE | SPEED | LIMIT | HAZARD, sign_type: 2, ..nav }), Waze { alerts: vec![], ..waze(&[]) }, None);
    }

    fn show(name: &str, view: View, nav: Option<Navigation>, waze: Waze, map: Option<&MapTexture>) -> Framebuffer {
        let mut canvas = Framebuffer::default();
        let state = DisplayState {
            connected: nav.is_some(),
            waydial: name != "nomap",
            navigation: nav,
            waze: Some(Arc::new(waze)),
            view,
            ..Default::default()
        };
        paint(&mut canvas, state, false, map);
        if let Ok(dir) = std::env::var("WAYDIAL_PREVIEW") {
            crate::screen::write_ppm(&canvas, &format!("{dir}/view-{name}.ppm"));
        }
        canvas
    }

    #[test]
    fn names_a_view_just_chosen() {
        for view in [View::Map, View::Turn, View::Bike] {
            let mut canvas = Framebuffer::default();
            let state = DisplayState { connected: true, view, picked: true, ..Default::default() };
            paint(&mut canvas, state.clone(), false, None);
            if let Ok(dir) = std::env::var("WAYDIAL_PREVIEW") {
                crate::screen::write_ppm(&canvas, &format!("{dir}/view-picked{}.ppm", view as u8));
            }
            let mut plain = Framebuffer::default();
            paint(&mut plain, DisplayState { picked: false, ..state }, false, None);
            assert!(canvas.pixels != plain.pixels);
        }
    }

    fn alerts(list: &[(u8, u16, u8)]) -> Vec<Alert> {
        list.iter()
            .map(|&(code, meters, kmh)| Alert { code, meters: Some(meters), kmh, ..Default::default() })
            .collect()
    }

    fn riding(flags: u8, maneuver: Maneuver, meters: u32, speed: u16, limit: u8) -> Navigation {
        Navigation {
            flags: flags | SPEED | if limit > 0 { LIMIT } else { 0 },
            maneuver,
            meters,
            speed_tenths: speed * 10,
            speed_limit: limit,
            excess: if flags & WARNING != 0 { speed - u16::from(limit) } else { 0 },
            ..Default::default()
        }
    }

    #[test]
    fn cameras_limits_and_prohibitions_lead_and_the_rest_stay_small() {
        let signs = |list: &[(u8, u16, u8)], own: Option<(u8, u16)>| {
            let own = own.map(|(sign_type, sign_meters)| Navigation { flags: HAZARD, sign_type, sign_meters, ..Default::default() });
            let waze = Some(Arc::new(Waze { alerts: alerts(list), ..Default::default() }));
            let signs = Signs::of(&DisplayState { waze, own, ..Default::default() }, Navigation::default());
            let id = |a: Option<Ahead>| a.map(|a| (a.sign, a.meters));
            (id(signs.main), id(signs.small))
        };
        // A nearer danger never takes the camera's place, a nearer prohibition does.
        assert_eq!(signs(&[(56, 40, 0), (2, 300, 0)], None), (Some((6, 300)), Some((12, 40))));
        assert_eq!(signs(&[(30, 60, 0), (2, 300, 0)], None), (Some((7, 60)), Some((6, 300))));
        assert_eq!(signs(&[(75, 90, 0)], None), (None, Some((13, 90))));
        // WayDial's signs join Waze's, once; a no-parking street does not hide a camera.
        assert_eq!(signs(&[(2, 300, 0)], Some((2, 0))), (Some((6, 300)), Some((2, 0))));
        assert_eq!(signs(&[(28, 70, 0)], Some((4, 50))), (Some((4, 70)), None));
        assert_eq!(signs(&[], Some((5, 50))), (Some((5, 50)), None));
    }

    #[test]
    fn turn_view_shows_turn_speed_and_alert() {
        let street = |turn, name: &str, list: &[(u8, u16, u8)]| Waze {
            turn,
            next_street: name.into(),
            alerts: alerts(list),
            ..Default::default()
        };
        let mut nav = riding(GUIDANCE | CAMERA, Maneuver::Left, 350, 47, 50);
        nav.sign_type = 6;
        let canvas = show("left", View::Turn, Some(nav), street(2, "Khuất Duy Tiến", &[(2, 300, 0)]), None);
        let lit = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
            y.flat_map(|y| x.clone().map(move |x| y * 240 + x)).filter(|&i| canvas.pixels[i] == WHITE).count()
        };
        // The arrow points left, both signs fill the middle, speed and distance stand below.
        assert!(lit(55..70, 20..44) > lit(88..103, 20..44));
        assert!(lit(25..110, 80..165) > 1500 && lit(130..218, 80..165) > 1500);
        assert!(lit(50..95, 172..192) > 60 && lit(125..205, 172..192) > 60);
        assert_eq!(canvas.pixels[2 * 240 + 120], BLACK);

        let over = riding(GUIDANCE | WARNING | HAZARD, Maneuver::Right, 1240, 67, 60);
        let canvas = show("over", View::Turn, Some(over), street(5, "Đại lộ Võ Nguyên Giáp kéo dài", &[(8, 300, 40)]), None);
        assert_eq!(canvas.pixels[2 * 240 + 120], RED);
        let ring = riding(GUIDANCE, Maneuver::Roundabout, 80, 32, 0);
        for code in [10, 11, 12, 20] {
            let waze = Waze { roundabout_exit: 3, ..street(code, "Trần Duy Hưng", &[]) };
            show(&format!("ring{code}"), View::Turn, Some(ring), waze, None);
        }
        for code in [1, 6, 7, 8, 9] {
            show(&format!("turn{code}"), View::Turn, Some(ring), street(code, "", &[(56, 120, 0)]), None);
        }
        show("arrive", View::Turn, Some(riding(GUIDANCE, Maneuver::Arrived, 0, 6, 40)), street(17, "", &[]), None);
        show("free", View::Turn, Some(riding(0, Maneuver::Straight, 0, 47, 50)), Waze::default(), None);
        show("alert", View::Turn, Some(riding(HAZARD, Maneuver::Straight, 0, 108, 100)), street(0, "", &[(1, 450, 0)]), None);
        show("waiting", View::Turn, None, Waze::default(), None);
    }

    #[test]
    fn map_view_fills_the_screen_and_falls_back_without_a_map() {
        use miniz_oxide::deflate::compress_to_vec_zlib;
        let packed = vec![0x77; crate::map::SIZE * crate::map::SIZE / 2];
        let map = MapTexture::decode(3, &compress_to_vec_zlib(&packed, 6), &mut Default::default()).unwrap();
        let mut nav = riding(GUIDANCE, Maneuver::Right, 90, 47, 50);
        nav.pose = Some(MapPose::new(3, (224.0, 300.0), 0.0));
        nav.route = RouteShape::from_meters(&[(0.0, -20.0), (0.0, 90.0), (80.0, 90.0)]);
        let canvas = show("plain", View::Map, Some(nav), Waze::default(), Some(&map));
        let road = canvas.pixels[200 * 240 + 160];
        assert!(road != BLACK && canvas.pixels[90 * 240 + 180] != BLACK);
        // The corners behind the round glass stay dark.
        assert_eq!(canvas.pixels[0], BLACK);
        nav.pose = Some(MapPose::new(4, (224.0, 300.0), 0.0));
        let canvas = show("nomap", View::Map, Some(nav), Waze::default(), Some(&map));
        assert_eq!(canvas.pixels[235 * 240 + 120], BLACK);
        assert!(canvas.pixels[214 * 240 + 120] == PANEL);
    }

    /// WAYDIAL_MAPS=<recorded packets> WAYDIAL_PREVIEW=<dir> cargo test --lib recorded_maps -- --ignored
    #[test]
    #[ignore]
    fn recorded_maps() {
        let Ok(maps) = std::env::var("WAYDIAL_MAPS") else { return };
        for (i, path) in std::fs::read_dir(maps).unwrap().map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "nav")).enumerate()
        {
            let mut nav = Navigation::decode(&std::fs::read(&path).unwrap()).unwrap();
            let map = MapTexture::decode(nav.pose.unwrap().id, &std::fs::read(path.with_extension("map")).unwrap(), &mut Default::default()).unwrap();
            nav.flags |= SPEED | LIMIT | if i % 3 == 1 { WARNING } else { 0 };
            (nav.speed_tenths, nav.speed_limit) = (if i % 3 == 1 { 670 } else { 470 }, 60);
            nav.excess = 7 * u16::from(i % 3 == 1);
            let list = [(2, 300, 0), (56, 120, 0), (8, 450, 50)][i % 3];
            let waze = Waze { alerts: if i % 4 == 3 { vec![] } else { alerts(&[list]) }, ..Default::default() };
            nav.sign_type = if list.0 == 2 && i % 4 != 3 { 6 } else { 0 };
            show(&format!("map{i}"), View::Map, Some(nav), waze, Some(&map));
        }
    }
}
