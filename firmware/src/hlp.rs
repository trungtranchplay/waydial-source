//! Waze HUD Link HLP/1 BLE receiver, adapted from the public reference SDK
//! https://wazemod.io.vn/tai-lieu/esp32/giao-thuc-hlp-v1
use crate::navigation::{Maneuver, Navigation, CAMERA, GUIDANCE, HAZARD, LIMIT, SPEED, WARNING};
use serde_json::Value;

/// Everything HLP/1 offers for driving, so the display decides what to show.
pub const DEV: &[u8] = concat!(
    r#"{"v":1,"t":"dev","name":"WayDial","fw":""#,
    env!("CARGO_PKG_VERSION"),
    r#"","proto":[1],"disp":{"w":240,"h":240,"color":1},"#,
    r#""can":["speed","limit","turn","lanes","street","eta","avgzone","alerts","device_config"],"#,
    r#""want":{"rate":4,"fields":["spd","lim","over","trn","trn2","dst","exit","lan","st","st2","#,
    r#""eta","rmin","rm","avg","avgL","avgR","avgP","alr","alrD","alrV","alrS","alrM","alrs"]}}"#,
    "\n"
)
.as_bytes();
pub const PONG: &[u8] = b"{\"v\":1,\"t\":\"pong\"}\n";
pub const TTL: u64 = 3000;
// Primary advertisement and active scan response each have a 31-byte budget.
// Incomplete 128-bit lists in BLE byte order. Android merges both lists.
pub const ADV: &[u8] = &[
    2, 1, 6, 17, 6, 0x01, 0x00, 0x4c, 0x50, 0x4c, 0x48, 0x9d, 0x9a, 0x48, 0x4c, 0x6e, 0x4d, 0x01,
    0x00, 0x7e, 0x8a,
];
pub const SCAN: &[u8] = &[
    17, 6, 0xc2, 0x2f, 0x0d, 0x87, 0xbb, 0xe9, 0x1a, 0x90, 0x74, 0x4f, 0x6b, 0x4c, 0x01, 0x00,
    0x4d, 0x9e, 11, 9, b'W', b'a', b'y', b'D', b'i', b'a', b'l', b' ', b'S', b'3',
];

/// Longest line the protocol allows, without its LF.
const MAX_LINE: usize = 511;
/// State lines nest four deep at most; this bounds the parser's recursion on a small stack.
const MAX_DEPTH: i32 = 6;

/// One sign or alert ahead, by its HLP/1 code (section 4.2).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Alert {
    pub code: u8,
    pub meters: Option<u16>,
    /// The new limit for codes 8 and 22, 0 without one.
    pub kmh: u8,
    /// Traffic jam: 1 light to 5 closed, 0 when unknown.
    pub jam: u8,
    pub delay_minutes: u16,
}

/// "avg" in HLP/1. In Vietnam this marks a no-overtaking zone, not an average-speed camera.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NoPassing {
    pub meters_left: u32,
    pub advised_kmh: u8,
    pub percent: u8,
}

/// What Waze Mod sends beyond the turn, speed and nearest sign that `Navigation` carries.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Waze {
    /// HLP/1 turn codes (section 4.1), 0 for none.
    pub turn: u8,
    pub turn_after: u8,
    pub roundabout_exit: u8,
    /// Left to right: the directions of each lane and the advised ones, as HLP/1 bit masks.
    pub lanes: Vec<(u8, u8)>,
    pub street: String,
    pub next_street: String,
    /// "HH:MM"
    pub arrival: String,
    pub minutes_left: u16,
    pub meters_left: u32,
    pub no_passing: Option<NoPassing>,
    /// Nearest first.
    pub alerts: Vec<Alert>,
}

#[derive(Default)]
pub struct Decoder {
    bytes: Vec<u8>,
    dropping: bool,
    seq: u32,
    last_ts: Option<u64>,
    session: Option<u32>,
    asked_again: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Event {
    State(Navigation, Waze),
    Ping,
    Clear,
    /// Waze Mod introduced itself. `ask` when it needs our declaration again.
    Hello { new_session: bool, ask: bool },
    /// Part of a settings change, for `Settings::handle`.
    Config(Value),
}

impl Decoder {
    pub fn lost_chunk(&mut self) {
        self.bytes.clear();
        self.dropping = true;
    }

    pub fn push(&mut self, chunk: &[u8], mut emit: impl FnMut(Event)) {
        for &b in chunk {
            if b == b'\n' {
                if !self.dropping && shallow(&self.bytes) {
                    if let Ok(v) = serde_json::from_slice::<Value>(&self.bytes) {
                        if let Some(event) = self.parse(&v) {
                            emit(event);
                        }
                    }
                }
                self.bytes.clear();
                self.dropping = false;
            } else if self.bytes.len() >= MAX_LINE {
                self.lost_chunk();
            } else if !self.dropping {
                self.bytes.push(b);
            }
        }
    }

    fn parse(&mut self, v: &Value) -> Option<Event> {
        if v["v"].as_u64()? != 1 {
            return None;
        }
        match v["t"].as_str()? {
            "ping" => Some(Event::Ping),
            "bye" => {
                self.last_ts = None;
                Some(Event::Clear)
            }
            "hi" => Some(self.hello(v)),
            "s" => self.state(v),
            "cfg_set_begin" | "cfg_set" | "cfg_set_commit" => Some(Event::Config(v.clone())),
            _ => None,
        }
    }

    fn hello(&mut self, v: &Value) -> Event {
        let session = v["sess"].as_u64().unwrap_or_default() as u32;
        let new_session = self.session != Some(session);
        let restarted = new_session && self.session.is_some();
        self.session = Some(session);
        if new_session {
            self.last_ts = None;
        }
        // Without our declaration within 500 ms Waze Mod settles on a default set without "alrs".
        let reduced = v["fields"]
            .as_array()
            .is_some_and(|fields| !fields.iter().any(|field| field == "alrs"));
        let ask = restarted || (reduced && !self.asked_again);
        self.asked_again = ask || (self.asked_again && !restarted);
        Event::Hello { new_session, ask }
    }

    fn state(&mut self, v: &Value) -> Option<Event> {
        if let Some(ts) = v["ts"].as_u64() {
            if self.last_ts.is_some_and(|old| ts < old) {
                return None;
            }
            self.last_ts = Some(ts);
        }
        self.seq = self.seq.wrapping_add(1);
        let mut n = Navigation {
            session: self.session.unwrap_or_default(),
            sequence: self.seq,
            ..Default::default()
        };
        let mut waze = Waze {
            street: text(v, "st"),
            next_street: text(v, "st2"),
            alerts: alerts(v),
            ..Default::default()
        };
        if let Some(spd) = v["spd"].as_u64().filter(|s| *s <= 270) {
            n.flags |= SPEED;
            n.speed_tenths = spd as u16 * 10;
        }
        if let Some(lim) = v["lim"].as_u64().filter(|s| (10..=150).contains(s)) {
            n.flags |= LIMIT;
            n.speed_limit = lim as u8;
            if on(v, "over") {
                n.excess = (n.speed_tenths / 10).saturating_sub(lim as u16);
                if n.excess > 0 {
                    n.flags |= WARNING;
                }
            }
        }
        if on(v, "nav") {
            waze.turn = number(v, "trn");
            waze.turn_after = number(v, "trn2");
            waze.roundabout_exit = number(v, "exit");
            waze.lanes = lanes(v);
            waze.arrival = text(v, "eta");
            waze.minutes_left = number(v, "rmin");
            waze.meters_left = number(v, "rm");
            use Maneuver::*;
            let dist = v["dst"].as_u64().filter(|d| *d <= 2_000_000);
            let turn = match waze.turn {
                1 => Some(Straight),
                2 | 4 | 6 | 13 | 15 => Some(Left),
                3 | 5 | 7 | 14 | 16 => Some(Right),
                8 => Some(UTurnLeft),
                9 => Some(UTurnRight),
                10..=12 | 19 | 20 => Some(Roundabout),
                // "Arrival" is the next instruction all along the last road, not only at the end.
                17 if dist.is_some_and(|d| d > 25) => Some(Straight),
                17 => Some(Arrived),
                _ => None,
            };
            if let Some(m) = turn {
                if m == Arrived || dist.is_some() {
                    n.flags |= GUIDANCE;
                    n.maneuver = m;
                    n.meters = if m == Arrived { 0 } else { dist.unwrap_or_default() as u32 };
                }
            }
        }
        if on(v, "avg") {
            waze.no_passing = Some(NoPassing {
                meters_left: number(v, "avgL"),
                advised_kmh: number(v, "avgR"),
                percent: number::<u8>(v, "avgP").min(100),
            });
        }
        // A camera takes the large badge even when something else is nearer.
        if let Some(alert) = waze.main_alert() {
            n.flags |= if camera(alert.code) { CAMERA } else { HAZARD };
            n.sign_type = match alert.code {
                80 | 81 => 1,
                28 => 4,
                29 => 5,
                code if camera(code) => 6,
                _ => 0,
            };
            n.sign_meters = alert.meters.unwrap_or_default();
        }
        Some(Event::State(n, waze))
    }
}

/// True for a line whose brackets nest no deeper than the protocol's own.
fn shallow(line: &[u8]) -> bool {
    let mut depth = 0;
    let mut deepest = 0;
    for b in line {
        match b {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            _ => {}
        }
        deepest = deepest.max(depth);
    }
    (1..=MAX_DEPTH).contains(&deepest)
}

fn on(v: &Value, key: &str) -> bool {
    v[key] == 1 || v[key] == true
}

/// A missing, negative or oversized number reads as 0, which HLP/1 uses for "none".
fn number<T: TryFrom<u64> + Default>(v: &Value, key: &str) -> T {
    v[key].as_u64().and_then(|n| T::try_from(n).ok()).unwrap_or_default()
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().chars().take(40).collect()
}

fn lanes(v: &Value) -> Vec<(u8, u8)> {
    let mask = |lane: &Value, i: usize| lane[i].as_u64().and_then(|m| u8::try_from(m).ok());
    let lanes = v["lan"].as_array().map(Vec::as_slice).unwrap_or_default();
    lanes
        .iter()
        .take(12)
        .filter_map(|lane| {
            let (directions, advised) = (mask(lane, 0)?, mask(lane, 1)?);
            Some((directions, advised & directions))
        })
        .collect()
}

/// The full list when it was sent, otherwise the single nearest alert.
fn alerts(v: &Value) -> Vec<Alert> {
    let read = |v: &Value, [code, meters, kmh, jam, delay]: [&str; 5]| Alert {
        code: number(v, code),
        meters: v[meters].as_u64().filter(|d| *d <= 9999).map(|d| d as u16),
        kmh: number(v, kmh),
        jam: number(v, jam),
        delay_minutes: number(v, delay),
    };
    let mut found: Vec<Alert> = match v["alrs"].as_array() {
        Some(list) if !list.is_empty() => {
            list.iter().take(4).map(|item| read(item, ["k", "d", "v", "s", "m"])).collect()
        }
        _ => vec![read(v, ["alr", "alrD", "alrV", "alrS", "alrM"])],
    };
    found.retain(|alert| alert.code != 0);
    found
}

pub fn camera(code: u8) -> bool {
    matches!(code, 2 | 3 | 40 | 42..=46)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(decoder: &mut Decoder, lines: &str) -> Vec<Event> {
        let mut events = vec![];
        for part in lines.as_bytes().chunks(7) {
            decoder.push(part, |e| events.push(e));
        }
        events
    }

    fn states(lines: &str) -> Vec<(Navigation, Waze)> {
        read(&mut Decoder::default(), lines)
            .into_iter()
            .filter_map(|e| if let Event::State(n, w) = e { Some((n, w)) } else { None })
            .collect()
    }

    #[test]
    fn fragmented_and_concatenated() {
        let events = read(&mut Decoder::default(), "{\"v\":1,\"t\":\"ping\"}\r\n{\"v\":1,\"t\":\"s\",\"nav\":1,\"spd\":67,\"lim\":60,\"over\":1,\"trn\":2,\"dst\":90,\"st\":\"Hà Nội\",\"alr\":4,\"alrD\":40,\"alrs\":[{\"k\":4,\"d\":40},{\"k\":2,\"d\":890}]}\n{\"v\":1,\"t\":\"bye\"}\n");
        let [Event::Ping, Event::State(n, waze), Event::Clear] = &events[..] else {
            panic!("{events:?}")
        };
        assert_eq!(
            (n.speed_tenths, n.speed_limit, n.excess, n.maneuver, n.meters),
            (670, 60, 7, Maneuver::Left, 90)
        );
        assert_eq!((n.sign_type, n.sign_meters), (6, 890));
        assert_eq!(n.flags, GUIDANCE | SPEED | LIMIT | WARNING | CAMERA);
        assert_eq!(waze.street, "Hà Nội");
        assert_eq!(waze.alerts.iter().map(|a| a.code).collect::<Vec<_>>(), [4, 2]);
    }

    #[test]
    fn reads_the_full_example_from_the_specification() {
        let (n, waze) = states(r#"{"v":1,"t":"s","nav":1,"spd":47,"lim":50,"over":0,"trn":10,"trn2":2,"dst":47,"exit":3,"lan":[[5,4],[1,1],[17,16]],"st":"Nguyễn Trãi","st2":"Khuất Duy Tiến","eta":"20:01","rmin":23,"rm":6742,"rkm":6.7,"avg":1,"avgL":800,"avgR":40,"avgP":35,"alr":8,"alrD":300,"alrs":[{"k":8,"d":300,"v":40},{"k":6,"d":800,"s":3,"m":4}],"ts":124890}
"#).remove(0);
        assert_eq!((n.maneuver, n.meters, n.flags), (Maneuver::Roundabout, 47, GUIDANCE | SPEED | LIMIT | HAZARD));
        assert_eq!(
            waze,
            Waze {
                turn: 10,
                turn_after: 2,
                roundabout_exit: 3,
                lanes: vec![(5, 4), (1, 1), (17, 16)],
                street: "Nguyễn Trãi".into(),
                next_street: "Khuất Duy Tiến".into(),
                arrival: "20:01".into(),
                minutes_left: 23,
                meters_left: 6742,
                no_passing: Some(NoPassing { meters_left: 800, advised_kmh: 40, percent: 35 }),
                alerts: vec![
                    Alert { code: 8, meters: Some(300), kmh: 40, ..Default::default() },
                    Alert { code: 6, meters: Some(800), jam: 3, delay_minutes: 4, ..Default::default() },
                ],
            }
        );
    }

    #[test]
    fn takes_the_most_lanes_and_alerts_a_line_can_hold() {
        let lanes = vec!["[1,1]"; 12].join(",");
        let alerts = vec![r#"{"k":2,"d":9}"#; 4].join(",");
        let line = format!("{{\"v\":1,\"t\":\"s\",\"nav\":1,\"lan\":[{lanes}],\"alrs\":[{alerts}]}}\n");
        let (_, waze) = states(&line).remove(0);
        assert_eq!((waze.lanes.len(), waze.alerts.len()), (12, 4));
        // Only the nearest alert, when the list was not negotiated or did not fit.
        let (n, waze) = states("{\"v\":1,\"t\":\"s\",\"alr\":56,\"alrD\":0}\n").remove(0);
        assert_eq!((n.flags, waze.alerts[0].meters), (HAZARD, Some(0)));
        assert!(states(&format!("{}1{}\n", "[".repeat(200), "]".repeat(200))).is_empty());
    }

    #[test]
    fn declares_itself_again_when_waze_mod_needs_it() {
        let hello = |new_session, ask| Event::Hello { new_session, ask };
        let full = "{\"v\":1,\"t\":\"hi\",\"sess\":5,\"fields\":[\"spd\",\"alrs\"]}\n";
        let reduced = "{\"v\":1,\"t\":\"hi\",\"sess\":5,\"fields\":[\"spd\"]}\n";
        let mut d = Decoder::default();
        // The defaults were chosen before our declaration arrived: ask once, never in a loop.
        assert_eq!(read(&mut d, reduced), [hello(true, true)]);
        assert_eq!(read(&mut d, reduced), [hello(false, false)]);
        assert_eq!(read(&mut d, full), [hello(false, false)]);
        // Waze Mod restarted: its clock starts over, so an old timestamp must not block it.
        read(&mut d, "{\"v\":1,\"t\":\"s\",\"ts\":900}\n");
        assert_eq!(read(&mut d, &full.replace('5', "6")), [hello(true, true)]);
        assert_eq!(read(&mut d, "{\"v\":1,\"t\":\"s\",\"ts\":3}\n").len(), 1);
    }

    #[test]
    fn arrives_only_at_the_end() {
        let turns: Vec<_> = states("{\"v\":1,\"t\":\"s\",\"nav\":1,\"trn\":17,\"dst\":1800}\n{\"v\":1,\"t\":\"s\",\"nav\":1,\"trn\":17,\"dst\":12}\n")
            .iter()
            .map(|(n, _)| (n.maneuver, n.meters))
            .collect();
        assert_eq!(turns, [(Maneuver::Straight, 1800), (Maneuver::Arrived, 0)]);
    }

    #[test]
    fn rejects_bad_lines_and_clears_missing_fields() {
        let mut d = Decoder::default();
        d.push(&[b' '; 512], |_| panic!());
        d.push(
            b"{\"v\":1,\"t\":\"s\"}\nno\n{\"v\":2,\"t\":\"s\"}\n",
            |_| panic!(),
        );
        let states = states("{\"v\":1,\"t\":\"s\",\"spd\":0,\"lim\":60,\"alr\":3,\"alrD\":890,\"ts\":200}\n{\"v\":1,\"t\":\"s\",\"ts\":199}\n{\"v\":1,\"t\":\"s\",\"spd\":12,\"lim\":0,\"ts\":300}\n");
        assert_eq!(states.len(), 2);
        assert_eq!(states[0].0.flags, SPEED | LIMIT | CAMERA);
        let (n, waze) = &states[1];
        assert_eq!((n.flags, n.sign_type, n.speed_limit), (SPEED, 0, 0));
        assert_eq!(*waze, Waze::default());
    }

    #[test]
    fn own_lines_fit_the_protocol() {
        assert!(ADV.len() <= 31 && SCAN.len() <= 31 && DEV.len() <= 512 && PONG.len() <= 20);
        let dev: Value = serde_json::from_slice(DEV).unwrap();
        assert_eq!(dev["want"]["fields"].as_array().unwrap().len(), 23);
        assert_eq!(DEV.iter().filter(|b| **b == b'\n').count(), 1);
    }
}
