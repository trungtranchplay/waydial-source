pub const GUIDANCE: u8 = 1;
pub const SPEED: u8 = 2;
pub const WARNING: u8 = 4;
pub const DEMO: u8 = 8;
pub const FROM_PHONE: u8 = 16;
pub const CAMERA: u8 = 32;
pub const HAZARD: u8 = 64;
pub const LIMIT: u8 = 128;
pub const EXPIRY_MS: u64 = 3500;
/// Bits of the read-only features characteristic. The app sends the speed limit byte and the
/// CAMERA/HAZARD/LIMIT flags only when ROAD_SIGNS is advertised, because older firmware rejects
/// any packet that carries them.
pub const FEATURE_ROAD_SIGNS: u8 = 1;
/// Feature bit for the route shape appended after the 20-byte packet. The app finds this by the
/// route characteristic 9e4d0006, since it does not read the features value.
pub const FEATURE_ROUTE_SHAPE: u8 = 2;
/// Feature bit for map patches (characteristic 9e4d0007) and the pose appended after the shape.
pub const FEATURE_MAP: u8 = 4;
pub const FEATURE_SIGN_DETAIL: u8 = 8;
pub const PACKET_SIZE: usize = 20;
pub const ROUTE_POINTS: usize = 16;

/// The route around the rider, drawn as the tilted map in the 3D view: up to ROUTE_POINTS
/// (right, forward) pairs in half metres, with the route heading pointing straight ahead.
/// Wire format after the packet: a count byte, then count little-endian i16 pairs.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RouteShape {
    len: u8,
    points: [(i16, i16); ROUTE_POINTS],
}

impl RouteShape {
    fn decode(data: &[u8]) -> Option<Self> {
        let (&count, rest) = data.split_first()?;
        let count = usize::from(count);
        if !(2..=ROUTE_POINTS).contains(&count) || rest.len() != count * 4 {
            return None;
        }
        let mut shape = Self {
            len: count as u8,
            ..Self::default()
        };
        for (point, bytes) in shape.points.iter_mut().zip(rest.chunks_exact(4)) {
            *point = (
                i16::from_le_bytes([bytes[0], bytes[1]]),
                i16::from_le_bytes([bytes[2], bytes[3]]),
            );
        }
        Some(shape)
    }

    pub fn from_meters(points: &[(f32, f32)]) -> Self {
        let mut shape = Self::default();
        for (slot, &(x, y)) in shape.points.iter_mut().zip(points) {
            *slot = ((x * 2.0) as i16, (y * 2.0) as i16);
            shape.len += 1;
        }
        shape
    }

    /// Points as (right, forward) metres.
    pub fn points(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.points[..usize::from(self.len)]
            .iter()
            .map(|&(x, y)| (f32::from(x) / 2.0, f32::from(y) / 2.0))
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Where the rider is on a map patch. Wire format after the route shape: patch id, then
/// little-endian x and y in 1/64 patch pixel and the route heading in 1/65536 turn from north.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MapPose {
    pub id: u8,
    x: i16,
    y: i16,
    heading: u16,
}

impl MapPose {
    pub fn new(id: u8, (x, y): (f32, f32), heading: f32) -> Self {
        Self {
            id,
            x: (x * 64.0) as i16,
            y: (y * 64.0) as i16,
            heading: (heading / std::f32::consts::TAU * 65536.0).round() as i32 as u16,
        }
    }

    fn decode(data: &[u8]) -> Option<Self> {
        let &[id, a, b, c, d, e, f] = data else {
            return None;
        };
        Some(Self {
            id,
            x: i16::from_le_bytes([a, b]),
            y: i16::from_le_bytes([c, d]),
            heading: u16::from_le_bytes([e, f]),
        })
    }

    pub fn position(&self) -> (f32, f32) {
        (f32::from(self.x) / 64.0, f32::from(self.y) / 64.0)
    }

    pub fn heading(&self) -> f32 {
        f32::from(self.heading) / 65536.0 * std::f32::consts::TAU
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Maneuver {
    #[default]
    Straight,
    Left,
    Right,
    Roundabout,
    Arrived,
    UTurnLeft,
    UTurnRight,
}

impl Maneuver {
    fn from_wire(value: u8) -> Option<Self> {
        use Maneuver::*;
        Some(match value {
            0 => Straight,
            1 => Left,
            2 => Right,
            3 => Roundabout,
            4 => Arrived,
            5 => UTurnLeft,
            6 => UTurnRight,
            _ => return None,
        })
    }

    pub fn is_left(self) -> bool {
        matches!(self, Self::Left | Self::UTurnLeft)
    }

    pub fn is_uturn(self) -> bool {
        matches!(self, Self::UTurnLeft | Self::UTurnRight)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Straight => "DI THANG",
            Self::Left => "RE TRAI",
            Self::Right => "RE PHAI",
            Self::Roundabout => "VONG XUYEN",
            Self::Arrived => "DA DEN NOI",
            Self::UTurnLeft | Self::UTurnRight => "QUAY DAU",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Navigation {
    pub session: u32,
    pub sequence: u32,
    pub meters: u32,
    pub speed_tenths: u16,
    pub excess: u16,
    pub flags: u8,
    pub speed_limit: u8,
    pub sign_type: u8,
    pub sign_meters: u16,
    pub maneuver: Maneuver,
    pub route: RouteShape,
    pub pose: Option<MapPose>,
}

impl Navigation {
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (packet, extra) = data.split_at_checked(PACKET_SIZE)?;
        let [1, flags, maneuver, speed_limit, session @ .., a, b, c, d] = packet else {
            return None;
        };
        let fields: &[u8; 12] = session.try_into().ok()?;
        let next = Self {
            session: u32::from_le_bytes(fields[0..4].try_into().ok()?),
            sequence: u32::from_le_bytes(fields[4..8].try_into().ok()?),
            meters: u32::from_le_bytes(fields[8..12].try_into().ok()?),
            speed_tenths: u16::from_le_bytes([*a, *b]),
            excess: u16::from_le_bytes([*c, *d]),
            flags: *flags,
            speed_limit: *speed_limit,
            sign_type: 0,
            sign_meters: 0,
            maneuver: Maneuver::from_wire(*maneuver)?,
            route: RouteShape::default(),
            pose: None,
        };
        let has_route = next.has(GUIDANCE);
        let has_speed = next.has(SPEED);
        let has_warning = next.has(WARNING);
        let has_limit = next.has(LIMIT);
        if next.meters > 2_000_000
            || next.speed_tenths > 2700
            || next.excess > 270
            || (!has_route && (next.meters != 0 || next.maneuver != Maneuver::Straight))
            || (next.maneuver == Maneuver::Arrived && next.meters != 0)
            || (!has_speed && next.speed_tenths != 0)
            || (has_warning != (next.excess > 0))
            || (has_warning && !has_speed)
            || (has_limit != (10..=150).contains(&next.speed_limit))
            || (!has_limit && next.speed_limit != 0)
        {
            return None;
        }
        // A malformed shape only costs the map; the turn and speed still show.
        let mut next = next;
        // Optional 5-byte extension after the base, route, or route + map pose.
        // Only accept a trailer at a valid boundary, never inside map coordinates.
        let mut extra = extra;
        if extra.len() >= 5 && next.flags & (CAMERA | HAZARD) != 0 {
            let (before, tail) = extra.split_at(extra.len() - 5);
            let shape_len = 1 + usize::from(extra[0]) * 4;
            if before.is_empty() || before.len() == shape_len || before.len() == shape_len + 7 {
                if let [0x57, 0x53, kind, lo, hi] = tail {
                    extra = before;
                    let meters = u16::from_le_bytes([*lo, *hi]);
                    if *kind <= 22 && meters <= 9999 {
                        next.sign_type = *kind;
                        next.sign_meters = meters;
                    }
                }
            }
        }
        if extra.first() == Some(&0) {
            // No route: riding freely, or off the route, but still on the map.
            next.pose = MapPose::decode(&extra[1..]);
        } else if next.has(GUIDANCE) && !extra.is_empty() {
            let (shape, pose) = extra.split_at((1 + usize::from(extra[0]) * 4).min(extra.len()));
            if let Some(route) = RouteShape::decode(shape) {
                next.route = route;
                next.pose = MapPose::decode(pose);
            }
        }
        Some(next)
    }

    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    /// Puts Waze's turn, speed, limit and alerts on this WayDial packet, which keeps its map and route.
    /// Whatever Waze leaves out stays as WayDial sent it.
    pub fn with_waze(mut self, waze: Navigation) -> Self {
        let own = self.flags;
        let mut take = |mask: u8| self.flags = self.flags & !mask | waze.flags & mask;
        if waze.has(SPEED) && (waze.has(WARNING) || own & WARNING == 0) {
            take(SPEED | WARNING);
            self.speed_tenths = waze.speed_tenths;
            self.excess = waze.excess;
        }
        if waze.has(LIMIT) {
            take(LIMIT);
            self.speed_limit = waze.speed_limit;
        }
        if waze.has(CAMERA | HAZARD) {
            take(CAMERA | HAZARD);
            self.sign_type = waze.sign_type;
            self.sign_meters = waze.sign_meters;
        }
        if waze.has(GUIDANCE) {
            take(GUIDANCE);
            self.maneuver = waze.maneuver;
            self.meters = waze.meters;
        }
        self
    }
}

#[derive(Default)]
pub struct Receiver {
    latest: Option<(Navigation, u64)>,
}

impl Receiver {
    /// Drops repeated and older packets. A new session is the app starting over, which it can do on
    /// the same connection: Waze Mod keeps the link up while WayDial restarts.
    pub fn accept(&mut self, packet: Navigation, now: u64) -> bool {
        if let Some((previous, _)) = self.latest {
            let forward = packet.sequence.wrapping_sub(previous.sequence);
            if packet.session == previous.session && !(1..0x8000_0000).contains(&forward) {
                return false;
            }
        }
        self.latest = Some((packet, now));
        true
    }

    pub fn session(&self) -> Option<u32> {
        self.latest.map(|(packet, _)| packet.session)
    }

    pub fn fresh(&self, now: u64) -> Option<Navigation> {
        let (packet, received) = self.latest?;
        (now.saturating_sub(received) < EXPIRY_MS).then_some(packet)
    }

    /// Decimetres ridden since the latest guidance or map packet at its speed, in 80 ms steps (the scene's
    /// frame rate) and at most 1.5 s, so the map can scroll between packets.
    pub fn travelled_dm(&self, now: u64) -> u16 {
        let Some((packet, received)) = self.latest else {
            return 0;
        };
        if !(packet.has(GUIDANCE) || packet.pose.is_some()) || !packet.has(SPEED) {
            return 0;
        }
        let age = now.saturating_sub(received).min(1500) / 80 * 80;
        // speed_tenths is km/h × 10; km/h × 10 × ms / 3600 = decimetres.
        (u64::from(packet.speed_tenths) * age / 3600) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_phone_guidance_frame_and_checks_expiry() {
        let bytes = [
            1, 23, 2, 0, 28, 0, 0, 0, 9, 0, 0, 0, 113, 0, 0, 0, 48, 2, 6, 0,
        ];
        let packet = Navigation::decode(&bytes).unwrap();
        assert_eq!(
            (
                packet.maneuver,
                packet.meters,
                packet.speed_tenths,
                packet.excess
            ),
            (Maneuver::Right, 113, 560, 6)
        );
        let mut receiver = Receiver::default();
        assert!(receiver.accept(packet, 200));
        assert!(!receiver.accept(packet, 300));
        assert_eq!(receiver.fresh(3699), Some(packet));
        assert_eq!(receiver.fresh(3700), None);
    }

    #[test]
    fn decodes_the_map_pose_after_the_route_shape() {
        let mut bytes = vec![
            1, GUIDANCE, 1, 0, 1, 0, 0, 0, 2, 0, 0, 0, 80, 0, 0, 0, 0, 0, 0, 0,
        ];
        bytes.extend([2, 0, 0, 0, 0, 0, 0, 100, 0]);
        assert_eq!(Navigation::decode(&bytes).unwrap().pose, None);
        bytes.extend([7, 0, 40, 64, 0, 0, 64]);
        let packet = Navigation::decode(&bytes).unwrap();
        assert!(!packet.route.is_empty());
        let pose = packet.pose.unwrap();
        assert_eq!((pose.id, pose.position()), (7, (160.0, 1.0)));
        assert_eq!(pose, MapPose::new(7, (160.0, 1.0), 90f32.to_radians()));
        // A cut-off pose costs only the map.
        bytes.pop();
        let packet = Navigation::decode(&bytes).unwrap();
        assert!(!packet.route.is_empty() && packet.pose.is_none());
    }

    #[test]
    fn decodes_the_map_pose_without_a_route() {
        let pose = [7, 0, 40, 64, 0, 0, 64];
        let mut bytes = vec![1, SPEED | CAMERA, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 104, 1, 0, 0];
        bytes.push(0);
        bytes.extend(pose);
        let packet = Navigation::decode(&bytes).unwrap();
        assert_eq!(packet.pose, MapPose::decode(&pose));
        assert!(packet.route.is_empty() && !packet.has(GUIDANCE));
        bytes.extend([0x57, 0x53, 6, 44, 1]);
        let signed = Navigation::decode(&bytes).unwrap();
        assert_eq!((signed.pose, signed.sign_type, signed.sign_meters), (packet.pose, 6, 300));
        // The map scrolls between packets without guidance too.
        let mut receiver = Receiver::default();
        assert!(receiver.accept(packet, 0));
        assert_eq!(receiver.travelled_dm(960), 96);
    }

    #[test]
    fn waze_alerts_keep_the_waydial_map() {
        let route = RouteShape::from_meters(&[(0.0, 0.0), (0.0, 90.0)]);
        let pose = Some(MapPose::new(3, (200.0, 220.0), 1.0));
        let guided = Navigation {
            flags: GUIDANCE | SPEED | LIMIT | HAZARD,
            maneuver: Maneuver::Left,
            meters: 90,
            speed_tenths: 400,
            speed_limit: 50,
            sign_type: 1,
            sign_meters: 40,
            route,
            pose,
            ..Default::default()
        };
        let waze = Navigation {
            flags: GUIDANCE | SPEED | WARNING | LIMIT | CAMERA,
            maneuver: Maneuver::Right,
            meters: 500,
            speed_tenths: 670,
            excess: 7,
            speed_limit: 60,
            sign_type: 6,
            sign_meters: 890,
            ..Default::default()
        };
        let both = guided.with_waze(waze);
        assert_eq!(both.flags, GUIDANCE | SPEED | WARNING | LIMIT | CAMERA);
        // Waze Mod leads: its turn replaces WayDial's, on WayDial's map and route line.
        assert_eq!((both.maneuver, both.meters), (Maneuver::Right, 500));
        assert_eq!((both.route, both.pose), (route, pose));
        assert_eq!((both.speed_tenths, both.excess, both.speed_limit), (670, 7, 60));
        assert_eq!((both.sign_type, both.sign_meters), (6, 890));
        // Without a WayDial route the turn comes from Waze and the map stays.
        let free = Navigation { pose, ..Default::default() }.with_waze(waze);
        assert_eq!((free.maneuver, free.meters, free.pose), (Maneuver::Right, 500, pose));
        // Waze with nothing to say changes nothing.
        assert_eq!(guided.with_waze(Navigation::default()), guided);
    }

    #[test]
    fn bubble_detail_keeps_turn_limit_and_pose() {
        let mut bytes = vec![
            1, GUIDANCE | SPEED | LIMIT | HAZARD, 2, 50, 1, 0, 0, 0, 2, 0, 0, 0,
            66, 0, 0, 0, 54, 1, 0, 0,
        ];
        for stage in 0..3 {
            if stage == 1 { bytes.extend([2, 0, 0, 0, 0, 0, 0, 100, 0]); }
            if stage == 2 { bytes.extend([7, 0, 40, 64, 0, 0, 64]); }
            let base = Navigation::decode(&bytes).unwrap();
            assert_eq!((base.sign_type, base.sign_meters), (0,0));
            let mut full = bytes.clone();
            full.extend([0x57,0x53,1,44,1]);
            let nav = Navigation::decode(&full).unwrap();
            assert_eq!((nav.speed_limit, nav.speed_tenths, nav.sign_type, nav.sign_meters), (50,310,1,300));
            assert_eq!((nav.route,nav.pose,nav.meters), (base.route,base.pose,66));
            *full.last_mut().unwrap() = 255;
            assert_eq!(Navigation::decode(&full).unwrap(), base);
        }
    }

    #[test]
    fn decodes_speed_limit_and_alert_flags() {
        let bytes = [
            1,
            GUIDANCE | SPEED | FROM_PHONE | LIMIT | CAMERA | HAZARD,
            1,
            60,
            1,
            0,
            0,
            0,
            2,
            0,
            0,
            0,
            80,
            0,
            0,
            0,
            200,
            1,
            0,
            0,
        ];
        let packet = Navigation::decode(&bytes).unwrap();
        assert_eq!(packet.speed_limit, 60);
        assert!(packet.has(LIMIT | CAMERA | HAZARD));
        let mut invalid = bytes;
        invalid[3] = 0;
        assert!(Navigation::decode(&invalid).is_none());
    }

    #[test]
    fn scrolls_by_the_distance_ridden_since_the_packet() {
        let packet = Navigation {
            flags: GUIDANCE | SPEED,
            speed_tenths: 360,
            meters: 200,
            maneuver: Maneuver::Right,
            ..Default::default()
        };
        let mut receiver = Receiver::default();
        assert_eq!(receiver.travelled_dm(0), 0);
        assert!(receiver.accept(packet, 1000));
        // 36 km/h is 10 m/s: 960 ms (rounded down to 80 ms steps) is 9.6 m.
        assert_eq!(receiver.travelled_dm(2000), 96);
        // Capped at 1.5 s, then rounded down to 1.44 s.
        assert_eq!(receiver.travelled_dm(9000), 144);
    }

    #[test]
    fn rejects_bad_metadata_and_accepts_sequence_wraparound() {
        let mut bytes = [0; 20];
        bytes[0] = 1;
        bytes[1] = WARNING;
        assert!(Navigation::decode(&bytes).is_none());
        let old = Navigation {
            sequence: u32::MAX,
            ..Default::default()
        };
        let mut receiver = Receiver::default();
        assert!(receiver.accept(old, 10));
        assert!(receiver.accept(Navigation::default(), 20));
        assert!(!receiver.accept(old, 30));
        let restarted = Navigation {
            session: 2,
            sequence: 1,
            ..Default::default()
        };
        assert!(receiver.accept(restarted, 40));
        assert!(!receiver.accept(restarted, 50));
        assert_eq!(receiver.fresh(60), Some(restarted));
    }
}
