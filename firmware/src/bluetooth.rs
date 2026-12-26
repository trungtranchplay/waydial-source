use crate::ota::Ota;
use esp32_nimble::{
    enums::{AuthReq, SecurityIOCap},
    uuid128, BLEDevice, NimbleProperties,
};
use esp_idf_svc::sys;
use std::ffi::CStr;
use std::sync::{
    mpsc::{channel, Sender},
    Arc, Mutex,
};
use waydial_firmware::{
    faces::{button, Dial, Faces, Message, Parts, Picture, Song, Weather, PICTURE_LIMIT},
    hlp, light,
    map::{Assembler, MapTexture},
    navigation::{Navigation, Receiver, DEMO, FEATURE_MAP, FEATURE_ROAD_SIGNS, FEATURE_ROUTE_SHAPE, FEATURE_SIGN_DETAIL},
    scene::{new_decoder, Vehicle},
    settings::{Settings, View},
    touch::Swipe,
    screen::{DisplayState, Update},
};

// Raise this whenever a characteristic is added, removed or reordered, so bonded phones are told
// once to read the services again.
const GATT_REVISION: u8 = 4;

#[derive(Default)]
pub struct Link {
    peer: Option<u16>,
    generation: u32,
    hud: Option<(Navigation, Arc<hlp::Waze>, u64)>,
    hud_frames: u32,
    view: View,
    vehicle: Vehicle,
    dial: Dial,
    /// Seconds on the rider's clock, and when the phone told them.
    clock: Option<(u32, u64)>,
    weather: Option<(Arc<Weather>, u64)>,
    song: Option<(Arc<Song>, u64)>,
    picture: Option<Arc<Picture>>,
    incoming_picture: Parts,
    picked_at: Option<u64>,
    light: u8,
    /// When the brightness panel was last touched, while it is open.
    lit_at: Option<u64>,
    passkey: Option<u32>,
    navigation: Receiver,
    incoming_map: Assembler,
    /// The newest two patches: packets name the older one until the phone knows the newer arrived.
    maps: [Option<Arc<MapTexture>>; 2],
    ota: Ota,
    secured: bool,
    announced_services: bool,
    changed_services: bool,
}

/// What the Waze Mod channel hands to its own thread.
enum HudInput {
    /// Swiped on the screen and already shown; to be saved and told to Waze Mod.
    Swiped(View),
    /// Chosen in the WayDial app and already shown; to be saved.
    Vehicle(Vehicle),
    Dial(Dial),
    /// Brightness, already in use; to be saved.
    Light(u8),
    /// A tap for WayDial to act on.
    Button(u8),
    Subscribed { generation: u32, peer: u16 },
    Chunk { generation: u32, serial: u32, peer: u16, at: u64, bytes: Vec<u8> },
}

/// Old enough to mislead.
const WEATHER_TTL: u64 = 3 * 3600 * 1000;
const PICTURE_MARK: [u8; 4] = *b"WDF1";
/// Start of the otherwise unused "ffat" partition: mark, length, then the packed picture.
const PICTURE_ROOM: usize = 0x20000;
const _: () = assert!(PICTURE_LIMIT + 8 <= PICTURE_ROOM);

fn picture_store() -> *const sys::esp_partition_t {
    unsafe {
        sys::esp_partition_find_first(
            sys::esp_partition_type_t_ESP_PARTITION_TYPE_DATA,
            sys::esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_DATA_FAT,
            c"ffat".as_ptr(),
        )
    }
}

/// The mark goes in last, so a power cut leaves no half picture.
fn save_picture(packed: &[u8]) -> Result<(), sys::EspError> {
    let store = picture_store();
    if store.is_null() {
        return sys::esp!(sys::ESP_ERR_NOT_FOUND);
    }
    let mut head = [0u8; 8];
    head[..4].copy_from_slice(&PICTURE_MARK);
    head[4..].copy_from_slice(&(packed.len() as u32).to_le_bytes());
    unsafe {
        sys::esp!(sys::esp_partition_erase_range(store, 0, PICTURE_ROOM))?;
        sys::esp!(sys::esp_partition_write(store, 8, packed.as_ptr().cast(), packed.len()))?;
        sys::esp!(sys::esp_partition_write(store, 0, head.as_ptr().cast(), head.len()))
    }
}

fn saved_picture() -> Option<Picture> {
    let store = picture_store();
    if store.is_null() {
        return None;
    }
    let read = |at: usize, out: &mut [u8]| {
        sys::esp!(unsafe { sys::esp_partition_read(store, at, out.as_mut_ptr().cast(), out.len()) }).ok()
    };
    let mut head = [0u8; 8];
    read(0, &mut head)?;
    let size = u32::from_le_bytes(head[4..].try_into().unwrap()) as usize;
    if head[..4] != PICTURE_MARK || size > PICTURE_LIMIT {
        return None;
    }
    let mut packed = vec![0; size];
    read(8, &mut packed)?;
    Picture::decode(0, &packed, &mut new_decoder())
}

/// Zlib data from the phone.
enum Packed {
    Map(u8, Vec<u8>),
    Picture(Vec<u8>),
}

/// Unpacks patches on their own thread, so neither the radio nor the picture waits for them.
fn start_unpacking(link: Arc<Mutex<Link>>) -> anyhow::Result<Sender<Packed>> {
    let (sender, patches) = channel::<Packed>();
    // Built here because the thread has a small stack.
    let mut decoder = new_decoder();
    std::thread::Builder::new()
        .name("map".into())
        .stack_size(8192)
        .spawn(move || {
            let mut pictures = 0;
            for packed in patches {
                let started = millis();
                let (id, bytes) = match packed {
                    Packed::Map(id, bytes) => (id, bytes),
                    Packed::Picture(bytes) => {
                        pictures += 1;
                        let picture = Picture::decode(pictures, &bytes, &mut decoder).map(Arc::new);
                        let usable = picture.is_some();
                        if usable {
                            link.lock().unwrap().picture = picture;
                        }
                        let saved = usable.then(|| save_picture(&bytes));
                        log::info!("Picture: {} bytes, usable {usable}, saved {saved:?}, {} ms", bytes.len(), millis() - started);
                        continue;
                    }
                };
                let texture = MapTexture::decode(id, &bytes, &mut decoder).map(Arc::new);
                log::info!(
                    "Map patch {id}: {} bytes, usable {}, {} ms",
                    bytes.len(),
                    texture.is_some(),
                    millis() - started
                );
                if texture.is_some() {
                    let mut state = link.lock().unwrap();
                    state.maps.swap(0, 1);
                    state.maps[0] = texture;
                }
            }
        })?;
    Ok(sender)
}

impl Link {
    pub fn snapshot(&mut self, now: u64) -> (DisplayState, bool, bool, Option<Arc<MapTexture>>) {
        let hud = self.hud.as_ref().filter(|(_, _, t)| now.saturating_sub(*t) < hlp::TTL);
        let waydial = self.navigation.fresh(now);
        // Waze has no map, so its alerts go on top of WayDial's packet instead of replacing it.
        let navigation = match (waydial, hud) {
            (Some(own), Some((waze, _, _))) if !own.has(DEMO) => Some(own.with_waze(*waze)),
            (own, waze) => waze.map(|(packet, _, _)| *packet).or(own),
        };
        let pose = navigation.and_then(|nav| nav.pose);
        // Only what the view shows, so the others are not drawn again every second.
        let song = self.song.as_ref().filter(|_| self.view == View::Music);
        let faces = Faces {
            dial: self.dial,
            now: self.clock.filter(|_| self.view == View::Clock)
                .map(|(seconds, at)| seconds.wrapping_add((now.saturating_sub(at) / 1000) as u32)),
            weather: self.weather.as_ref()
                .filter(|(_, at)| matches!(self.view, View::Clock | View::Weather) && now.saturating_sub(*at) < WEATHER_TTL)
                .map(|(weather, _)| Arc::clone(weather)),
            position: song.map_or(0, |(song, at)| {
                let since = if song.playing { now.saturating_sub(*at) / 1000 } else { 0 };
                song.position.saturating_add(since as u32).min(song.duration)
            }),
            song: song.map(|(song, _)| Arc::clone(song)),
            picture: self.picture.clone().filter(|_| self.view == View::Clock && self.dial == Dial::Photo),
        };
        let map = self
            .maps
            .iter()
            .flatten()
            .find(|map| pose.is_some_and(|pose| pose.id == map.id()));
        (
            DisplayState {
                connected: self.peer.is_some(),
                waydial: waydial.is_some(),
                navigation,
                own: waydial.filter(|own| hud.is_some() && !own.has(DEMO)),
                waze: hud.map(|(_, waze, _)| Arc::clone(waze)),
                passkey: self.passkey,
                update: self.ota.update(),
                view: self.view,
                vehicle: self.vehicle,
                faces,
                picked: self.picked_at.is_some_and(|at| now.saturating_sub(at) < 1500),
                light: self.light,
                lighting: self.lighting(now),
                travelled_dm: if waydial.is_some() { self.navigation.travelled_dm(now) } else { 0 },
            },
            self.ota.reboot_due(now),
            std::mem::take(&mut self.changed_services),
            map.cloned(),
        )
    }

    fn lighting(&self, now: u64) -> bool {
        self.lit_at.is_some_and(|at| now.saturating_sub(at) < light::OPEN_MS)
    }

    fn show(&mut self, view: View) {
        self.view = view;
        self.picked_at = Some(millis());
    }
}

pub fn millis() -> u64 {
    // ESP-IDF returns elapsed microseconds from a monotonic timer.
    unsafe { sys::esp_timer_get_time() as u64 / 1000 }
}

/// Runs `work` on this firmware's own NVS namespace.
fn with_storage<T>(work: impl FnOnce(sys::nvs_handle_t) -> Result<T, sys::EspError>) -> Result<T, sys::EspError> {
    let mut nvs = 0;
    unsafe {
        sys::esp!(sys::nvs_open(c"waydial".as_ptr(), sys::nvs_open_mode_t_NVS_READWRITE, &mut nvs))?;
        let result = work(nvs);
        sys::nvs_close(nvs);
        result
    }
}

fn stored(key: &CStr) -> Option<u8> {
    let mut value = 0;
    with_storage(|nvs| sys::esp!(unsafe { sys::nvs_get_u8(nvs, key.as_ptr(), &mut value) })).ok()?;
    Some(value)
}

fn store(key: &CStr, value: u8) -> Result<(), sys::EspError> {
    with_storage(|nvs| unsafe {
        sys::esp!(sys::nvs_set_u8(nvs, key.as_ptr(), value))?;
        sys::esp!(sys::nvs_commit(nvs))
    })
}

/// The brightness to start with, read before Bluetooth so the screen does not flash at night.
pub fn stored_light() -> u8 {
    // Leaves a failure to `start`, which must not go on without the stored bonds.
    let ready = unsafe { sys::nvs_flash_init() } == sys::ESP_OK;
    light::from_stored(if ready { stored(c"light") } else { None })
}

fn stored_view() -> View {
    stored(c"view").map_or(View::default(), View::from_stored)
}

fn store_view(view: View) -> bool {
    let saved = store(c"view", view as u8);
    log::info!("View {view:?} chosen, saved {saved:?}");
    saved.is_ok()
}

/// Tells bonded phones that the services changed, once per GATT revision.
pub fn announce_services() -> anyhow::Result<()> {
    let mut nvs = 0;
    unsafe {
        sys::esp!(sys::nvs_open(
            c"waydial".as_ptr(),
            sys::nvs_open_mode_t_NVS_READWRITE,
            &mut nvs
        ))?;
        let mut announced = 0;
        let read = sys::nvs_get_u8(nvs, c"gatt_rev".as_ptr(), &mut announced);
        let result = if read == sys::ESP_OK && announced == GATT_REVISION {
            Ok(())
        } else {
            log::info!("Announcing GATT revision {GATT_REVISION}");
            sys::ble_svc_gatt_changed(1, u16::MAX);
            sys::esp!(sys::nvs_set_u8(nvs, c"gatt_rev".as_ptr(), GATT_REVISION))
                .and_then(|()| sys::esp!(sys::nvs_commit(nvs)))
        };
        sys::nvs_close(nvs);
        Ok(result?)
    }
}

/// Drops this phone's pending indications. NimBLE ends a connection 30 s after an indication the
/// phone never confirms, then sends it again on the next one, so the link would drop every 30 s.
fn forget_pending_indications(peer: sys::ble_addr_t) {
    let mut key = sys::ble_store_key_cccd {
        peer_addr: peer,
        ..Default::default()
    };
    // The store keys bonds by plain public/random type, without the "resolved identity" bit.
    key.peer_addr.type_ &= 1;
    let mut value = sys::ble_store_value_cccd::default();
    while unsafe { sys::ble_store_read_cccd(&key, &mut value) } == 0 {
        if value.value_changed() != 0 {
            value.set_value_changed(0);
            let result = unsafe { sys::ble_store_write_cccd(&value) };
            log::info!("Cleared an unconfirmed indication: {result}");
        }
        key.idx += 1;
    }
}

/// Changes the view or the brightness when the rider swipes and taps.
pub struct Swiper {
    link: Arc<Mutex<Link>>,
    queue: std::sync::mpsc::SyncSender<HudInput>,
}

impl Swiper {
    pub fn swipe(&self, swipe: Swipe) {
        let mut state = self.link.lock().unwrap();
        if state.passkey.is_some() || state.ota.update() != Update::Idle {
            return;
        }
        let now = millis();
        if swipe == Swipe::Up {
            state.lit_at = Some(now);
            return;
        }
        // Any other swipe only puts the open panel away.
        if state.lighting(now) || swipe == Swipe::Down {
            state.lit_at = None;
            return;
        }
        let view = state.view.swiped(swipe);
        state.show(view);
        drop(state);
        // The radio never waits for this thread, so waiting for room is harmless.
        let _ = self.queue.send(HudInput::Swiped(view));
    }

    pub fn tap(&self, x: i32, y: i32) {
        let mut state = self.link.lock().unwrap();
        let free = state.passkey.is_none() && state.ota.update() == Update::Idle;
        let now = millis();
        if free && state.lighting(now) {
            state.lit_at = Some(now);
            let level = light::tapped(state.light, y);
            let changed = std::mem::replace(&mut state.light, level) != level;
            drop(state);
            if changed {
                let _ = self.queue.send(HudInput::Light(level));
            }
            return;
        }
        let shown = free && state.view == View::Music && state.song.is_some();
        drop(state);
        if let Some(code) = button(x, y).filter(|_| shown) {
            let _ = self.queue.send(HudInput::Button(code));
        }
    }
}

pub fn start(link: Arc<Mutex<Link>>) -> anyhow::Result<Swiper> {
    // Guard the stored bonds before the BLE library's NVS initialization fallback.
    let nvs = unsafe { sys::nvs_flash_init() };
    anyhow::ensure!(
        nvs == sys::ESP_OK,
        "Could not open the existing BLE bond store: {nvs}"
    );
    let mut settings = Settings::new(stored_view());
    let mut saved_vehicle = stored(c"vehicle").and_then(Vehicle::from_wire).unwrap_or_default();
    let mut saved_dial = stored(c"dial").and_then(Dial::from_wire).unwrap_or_default();
    let picture = saved_picture().map(Arc::new);
    log::info!("Watch face {saved_dial:?}, own picture {}", picture.is_some());
    {
        let mut state = link.lock().unwrap();
        state.view = settings.view;
        state.vehicle = saved_vehicle;
        state.dial = saved_dial;
        state.light = stored_light();
        state.picture = picture;
    }
    // Keep parsing, allocation, flash writes and longer replies off the NimBLE host stack. Detect a
    // dropped chunk even if the bounded queue was full when it arrived.
    let (queue, inputs) = std::sync::mpsc::sync_channel::<HudInput>(12);
    let device = BLEDevice::take();
    device.set_preferred_mtu(517)?;
    device
        .security()
        .set_auth(AuthReq::all())
        .set_io_cap(SecurityIOCap::DisplayOnly)
        .resolve_rpa();
    let server = device.get_server();
    server.advertise_on_disconnect(true);
    let data = Arc::clone(&link);
    server.on_connect(move |server, peer| {
        let mut state = data.lock().unwrap();
        if state.peer.is_some() {
            let _ = server.disconnect(peer.conn_handle());
            return;
        }
        state.peer = Some(peer.conn_handle());
        state.generation = state.generation.wrapping_add(1);
        state.hud = None;
        state.secured = false;
        state.incoming_map = Assembler::default();
        state.maps = Default::default();
        state.navigation = Receiver::default();
        state.passkey = None;
        log::info!("BLE peer connected");
    });
    let data = Arc::clone(&link);
    server.on_disconnect(move |peer, reason| {
        let mut state = data.lock().unwrap();
        if state.peer == Some(peer.conn_handle()) {
            state.peer = None;
            state.hud = None;
            state.song = None;
            state.incoming_picture = Parts::default();
            state.passkey = None;
            state.navigation = Receiver::default();
            state.ota.disconnect();
            if std::mem::take(&mut state.secured) {
                forget_pending_indications(peer.id_address().into());
            }
        }
        log::info!("BLE peer disconnected {reason:?}");
    });
    let data = Arc::clone(&link);
    server.on_passkey_request(move || {
        // The Bluetooth controller is running when the ESP32 RNG is sampled.
        let mut value = unsafe { sys::esp_random() };
        while value >= 4_294_000_000 {
            value = unsafe { sys::esp_random() };
        }
        let code = value % 1_000_000;
        data.lock().unwrap().passkey = Some(code);
        code
    });
    let data = Arc::clone(&link);
    server.on_authentication_complete(move |_, peer, result| {
        let mut state = data.lock().unwrap();
        if state.peer == Some(peer.conn_handle()) {
            state.passkey = None;
            state.secured = result.is_ok();
        }
        if result.is_ok() && !state.announced_services {
            state.announced_services = true;
            state.changed_services = true;
        }
        log::info!("BLE authentication {result:?}");
    });

    let service_id = uuid128!("9e4d0001-4c6b-4f74-901a-e9bb870d2fc2");
    let write =
        NimbleProperties::WRITE | NimbleProperties::WRITE_ENC | NimbleProperties::WRITE_AUTHEN;
    let service = server.create_service(service_id);
    let mut service = service.lock();
    let nav =
        service.create_characteristic(uuid128!("9e4d0002-4c6b-4f74-901a-e9bb870d2fc2"), write);
    let data = Arc::clone(&link);
    nav.lock().on_write(move |args| {
        let mut state = data.lock().unwrap();
        if state.peer == Some(args.desc().conn_handle()) && state.ota.update() == Update::Idle {
            if let Some(packet) = Navigation::decode(args.recv_data()) {
                if state.navigation.session() != Some(packet.session) {
                    log::info!("WayDial session started");
                }
                state.navigation.accept(packet, millis());
            }
        }
    });
    let control = service.create_characteristic(
        uuid128!("9e4d0003-4c6b-4f74-901a-e9bb870d2fc2"),
        write | NimbleProperties::READ | NimbleProperties::READ_ENC | NimbleProperties::READ_AUTHEN,
    );
    let data = Arc::clone(&link);
    control.lock().on_read(move |attribute, peer| {
        let state = data.lock().unwrap();
        if state.peer == Some(peer.conn_handle()) {
            attribute.set_value(&state.ota.status());
        } else {
            attribute.set_value(&[0; 12]);
        }
    });
    let data = Arc::clone(&link);
    control.lock().on_write(move |args| {
        let mut state = data.lock().unwrap();
        if state.peer == Some(args.desc().conn_handle()) {
            if let [operation] = args.recv_data() {
                if *operation == 1 && state.ota.update() != Update::Restarting {
                    state.navigation = Receiver::default();
                    state.hud = None;
                }
                state.ota.control(*operation, millis());
            }
        }
    });
    let upload =
        service.create_characteristic(uuid128!("9e4d0004-4c6b-4f74-901a-e9bb870d2fc2"), write);
    let data = Arc::clone(&link);
    upload.lock().on_write(move |args| {
        let mut state = data.lock().unwrap();
        if state.peer == Some(args.desc().conn_handle()) {
            state.ota.append(args.recv_data());
        }
    });
    service
        .create_characteristic(
            uuid128!("9e4d0005-4c6b-4f74-901a-e9bb870d2fc2"),
            NimbleProperties::READ,
        )
        .lock()
        .set_value(&[FEATURE_ROAD_SIGNS | FEATURE_ROUTE_SHAPE | FEATURE_MAP | FEATURE_SIGN_DETAIL]);
    // Present only so the app can find route-shape support without a GATT read.
    service
        .create_characteristic(
            uuid128!("9e4d0006-4c6b-4f74-901a-e9bb870d2fc2"),
            NimbleProperties::READ,
        )
        .lock()
        .set_value(&[FEATURE_ROUTE_SHAPE]);
    let map =
        service.create_characteristic(uuid128!("9e4d0007-4c6b-4f74-901a-e9bb870d2fc2"), write);
    service
        .create_characteristic(
            uuid128!("9e4d0008-4c6b-4f74-901a-e9bb870d2fc2"),
            NimbleProperties::READ,
        )
        .lock()
        .set_value(&[FEATURE_SIGN_DETAIL]);
    let unpacker = start_unpacking(Arc::clone(&link))?;
    let map_unpacker = unpacker.clone();
    let map_link = Arc::clone(&link);
    map.lock().on_write(move |args| {
        let mut state = map_link.lock().unwrap();
        if state.peer != Some(args.desc().conn_handle()) || state.ota.update() != Update::Idle {
            return;
        }
        if let Some(patch) = state.incoming_map.push(args.recv_data()) {
            let _ = map_unpacker.send(Packed::Map(patch.0, patch.1));
        }
    });
    // Authenticated, read-only diagnostics. Report only fresh HLP data, no position.
    let stats = service.create_characteristic(
        uuid128!("9e4d0009-4c6b-4f74-901a-e9bb870d2fc2"),
        NimbleProperties::READ | NimbleProperties::READ_ENC | NimbleProperties::READ_AUTHEN,
    );
    let data = Arc::clone(&link);
    stats.lock().on_read(move |attr, peer| {
        let state = data.lock().unwrap();
        let mut out = [0u8; 16];
        if state.peer == Some(peer.conn_handle()) {
            out[..4].copy_from_slice(b"HLP1");
            out[4..8].copy_from_slice(&state.hud_frames.to_le_bytes());
            if let Some((nav, _, at)) = &state.hud {
                let age = millis().saturating_sub(*at);
                if age < hlp::TTL {
                    out[8] = nav.speed_limit;
                    out[9] = nav.sign_type;
                    out[10..12].copy_from_slice(&nav.sign_meters.to_le_bytes());
                    out[12..14].copy_from_slice(&(age as u16).to_le_bytes());
                    out[14] = nav.flags;
                    out[15] = 1;
                }
            }
        }
        attr.set_value(&out);
    });
    let vehicle =
        service.create_characteristic(uuid128!("9e4d000a-4c6b-4f74-901a-e9bb870d2fc2"), write);
    let data = Arc::clone(&link);
    let chosen = queue.clone();
    vehicle.lock().on_write(move |args| {
        let mut state = data.lock().unwrap();
        if state.peer != Some(args.desc().conn_handle()) {
            return;
        }
        if let Some(vehicle) = args.recv_data().first().copied().and_then(Vehicle::from_wire) {
            state.vehicle = vehicle;
            let _ = chosen.try_send(HudInput::Vehicle(vehicle));
        }
    });
    // Time, weather, music and watch faces from WayDial.
    let extras =
        service.create_characteristic(uuid128!("9e4d000b-4c6b-4f74-901a-e9bb870d2fc2"), write);
    let data = Arc::clone(&link);
    let chosen = queue.clone();
    extras.lock().on_write(move |args| {
        let now = millis();
        let mut state = data.lock().unwrap();
        if state.peer != Some(args.desc().conn_handle()) || state.ota.update() != Update::Idle {
            return;
        }
        match Message::decode(args.recv_data()) {
            Some(Message::Time(seconds)) => state.clock = Some((seconds, now)),
            Some(Message::Weather(weather)) => state.weather = Some((Arc::new(weather), now)),
            Some(Message::Song(song)) => state.song = song.map(|song| (Arc::new(song), now)),
            Some(Message::Dial(dial)) => {
                state.dial = dial;
                let _ = chosen.try_send(HudInput::Dial(dial));
            }
            Some(Message::Picture { index, count, data }) => {
                if let Some(packed) = state.incoming_picture.push(index, count, data) {
                    let _ = unpacker.send(Packed::Picture(packed));
                }
            }
            None => log::warn!("Unreadable extra of {} bytes", args.recv_data().len()),
        }
    });
    // Taps on the music view, for WayDial to act on.
    let taps = service.create_characteristic(
        uuid128!("9e4d000c-4c6b-4f74-901a-e9bb870d2fc2"),
        NimbleProperties::NOTIFY,
    );
    drop(service);

    // Separate, authenticated service. HUD writes cannot reach the OTA decoder.
    let hud = server.create_service(uuid128!("8a7e0001-4d6e-4c48-9a9d-484c504c0001"));
    let mut hud = hud.lock();
    let tx = hud.create_characteristic(
        uuid128!("8a7e0002-4d6e-4c48-9a9d-484c504c0001"),
        write | NimbleProperties::WRITE_NO_RSP,
    );
    let rx = hud.create_characteristic(
        uuid128!("8a7e0003-4d6e-4c48-9a9d-484c504c0001"),
        NimbleProperties::NOTIFY,
    );
    let swiper = Swiper { link: Arc::clone(&link), queue: queue.clone() };
    let data = Arc::clone(&link);
    let subscribed = queue.clone();
    rx.lock().on_subscribe(move |_, peer, flags| {
        if !flags.is_empty() {
            let generation = data.lock().unwrap().generation;
            let _ = subscribed.try_send(HudInput::Subscribed { generation, peer: peer.conn_handle() });
        }
    });
    let data = Arc::clone(&link);
    let mut serial = 0u32;
    tx.lock().on_write(move |args| {
        let peer = args.desc().conn_handle();
        let state = data.lock().unwrap();
        if state.peer == Some(peer) && state.ota.update() == Update::Idle {
            serial = serial.wrapping_add(1);
            let _ = queue.try_send(HudInput::Chunk {
                generation: state.generation,
                serial,
                peer,
                at: millis(),
                bytes: args.recv_data().to_vec(),
            });
        }
    });
    let notify = Arc::clone(&rx);
    std::thread::Builder::new().name("waze-hlp".into()).stack_size(16384).spawn(move || {
        // One line, in pieces that fit the connection. NimBLE refuses a piece while its buffers
        // are full, and a line cut short would spoil the next one, so wait for room.
        let send = |line: &[u8], peer: u16| {
            let size = usize::from(unsafe { sys::ble_att_mtu(peer) }.saturating_sub(3)).max(20);
            line.chunks(size).all(|part| {
                (0..50).any(|attempt| {
                    if attempt > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    notify.lock().notify_with(part, peer).is_ok()
                })
            })
        };
        let mut decoder = hlp::Decoder::default();
        let (mut epoch, mut expected) = (0, 0);
        // The phone that has said hello on this connection.
        let mut greeted = None;
        for input in inputs {
            let (generation, serial, peer, at, bytes) = match input {
                HudInput::Swiped(view) => {
                    settings.choose(view);
                    store_view(view);
                    let current = link.lock().unwrap().generation == epoch;
                    if let Some(peer) = greeted.filter(|_| current) {
                        let told = settings.schema().iter().all(|line| send(line.as_bytes(), peer));
                        log::info!("New view told to Waze Mod: {told}");
                    }
                    continue;
                }
                HudInput::Vehicle(vehicle) => {
                    if vehicle != saved_vehicle {
                        let saved = store(c"vehicle", vehicle as u8);
                        log::info!("Vehicle {vehicle:?} chosen, saved {saved:?}");
                        if saved.is_ok() {
                            saved_vehicle = vehicle;
                        }
                    }
                    continue;
                }
                HudInput::Dial(dial) => {
                    if dial != saved_dial {
                        let saved = store(c"dial", dial as u8);
                        log::info!("Watch face {dial:?} chosen, saved {saved:?}");
                        if saved.is_ok() {
                            saved_dial = dial;
                        }
                    }
                    continue;
                }
                HudInput::Light(level) => {
                    let saved = store(c"light", level);
                    log::info!("Brightness {level} chosen, saved {saved:?}");
                    continue;
                }
                HudInput::Button(code) => {
                    let peer = link.lock().unwrap().peer;
                    let told = peer.map(|peer| taps.lock().notify_with(&[code], peer));
                    log::info!("Music button {code} told: {told:?}");
                    continue;
                }
                HudInput::Subscribed { generation, peer } => {
                    if link.lock().unwrap().generation == generation {
                        log::info!("Waze Mod subscribed, declaration sent: {}", send(hlp::DEV, peer));
                    }
                    continue;
                }
                HudInput::Chunk { generation, serial, peer, at, bytes } => (generation, serial, peer, at, bytes),
            };
            if epoch != generation {
                decoder = hlp::Decoder::default();
                epoch = generation;
                greeted = None;
            } else if serial != expected {
                decoder.lost_chunk();
            }
            expected = serial.wrapping_add(1);
            decoder.push(&bytes, |event| {
                let mut state = link.lock().unwrap();
                if state.generation != generation || state.peer != Some(peer)
                    || state.ota.update() != Update::Idle { return; }
                match event {
                    hlp::Event::Ping => {
                        drop(state);
                        send(hlp::PONG, peer);
                    }
                    hlp::Event::Clear => state.hud = None,
                    hlp::Event::Hello { new_session, ask } => {
                        if new_session {
                            state.hud = None;
                        }
                        drop(state);
                        log::info!("Waze Mod said hello, new session {new_session}, declare again {ask}");
                        if ask {
                            send(hlp::DEV, peer);
                        }
                        greeted = Some(peer);
                        let described = settings.schema().iter().all(|line| send(line.as_bytes(), peer));
                        log::info!("Settings offered to Waze Mod: {described}");
                    }
                    hlp::Event::Config(line) => {
                        drop(state);
                        let before = settings.view;
                        if let Some(answer) = settings.handle(&line, store_view) {
                            if settings.view != before {
                                link.lock().unwrap().show(settings.view);
                            }
                            send(answer.as_bytes(), peer);
                        }
                    }
                    hlp::Event::State(nav, waze) => {
                        // Which kinds of data arrive, never their content: no streets, no places.
                        if state.hud.is_none() {
                            log::info!(
                                "Waze Mod data: flags {:#04x}, turn {}, street {}, lanes {}, arrival {}, alerts {}",
                                nav.flags, waze.turn != 0, !waze.street.is_empty(), waze.lanes.len(),
                                !waze.arrival.is_empty(), waze.alerts.len()
                            );
                        }
                        state.hud = Some((nav, Arc::new(waze), at));
                        state.hud_frames = state.hud_frames.wrapping_add(1);
                    }
                }
            });
        }
    })?;
    drop(hud);
    server.start()?;
    let mut advertising = device.get_advertising().lock();
    advertising.scan_response(true).set_raw_data(hlp::ADV)?;
    advertising.set_raw_scan_response_data(hlp::SCAN)?;
    advertising.start()?;
    log::info!("BLE advertising");
    Ok(swiper)
}
