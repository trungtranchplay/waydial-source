#[cfg(target_os = "espidf")]
mod bluetooth;
#[cfg(target_os = "espidf")]
mod ota;

#[cfg(target_os = "espidf")]
mod device {
    use crate::bluetooth::{self, Link, Swiper};
    use anyhow::{anyhow, Result};
    use esp_idf_svc::{
        hal::{
            delay::{Delay, FreeRtos, TickType},
            gpio::{AnyIOPin, Input, InterruptType, PinDriver, Pull},
            i2c::{I2cConfig, I2cDriver},
            ledc::{config::TimerConfig, LedcDriver, LedcTimerDriver},
            peripherals::Peripherals,
            spi::{config, Dma, SpiDeviceDriver},
            units::FromValueType,
        },
        log::EspLogger,
        sys,
    };
    use mipidsi::{
        interface::SpiInterface,
        models::GC9A01,
        options::{ColorInversion, ColorOrder, Orientation},
        Builder,
    };
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    };
    use waydial_firmware::{
        light,
        navigation::{Maneuver, CAMERA, GUIDANCE, HAZARD, LIMIT, SPEED},
        scene,
        settings::View,
        screen::{self, Framebuffer, Update, SIZE},
        touch::Swipes,
    };

    static TOUCHED: AtomicBool = AtomicBool::new(false);
    const TOUCH: u8 = 0x15;

    pub fn run() -> Result<()> {
        sys::link_patches();
        EspLogger::initialize_default();
        let peripherals = Peripherals::take()?;
        let pins = peripherals.pins;

        // Fast enough not to flicker in a camera or a moving glance.
        let timer = LedcTimerDriver::new(peripherals.ledc.timer0, &TimerConfig::new().frequency(5.kHz().into()))?;
        let mut backlight = LedcDriver::new(peripherals.ledc.channel0, timer, pins.gpio42)?;
        backlight.set_duty(0)?;
        let spi = SpiDeviceDriver::new_single(
            peripherals.spi2,
            pins.gpio3,
            pins.gpio10,
            None::<AnyIOPin<'_>>,
            Some(pins.gpio2),
            &config::DriverConfig::new().dma(Dma::Auto(4096)),
            &config::Config::new().baudrate(32.MHz().into()),
        )?;
        let mut spi_buffer = [0u8; 2048];
        let bus = SpiInterface::new(spi, PinDriver::output(pins.gpio18)?, &mut spi_buffer);
        // BGR with panel inversion. No horizontal flip: with MADCTL MX set the panel showed
        // mirrored text on the real board.
        let mut display = Builder::new(GC9A01, bus)
            .reset_pin(PinDriver::output(pins.gpio21)?)
            .orientation(Orientation::new())
            .color_order(ColorOrder::Bgr)
            .invert_colors(ColorInversion::Inverted)
            .init(&mut Delay::new_default())
            .map_err(|err| anyhow!("GC9A01 initialization: {err:?}"))?;
        let mut canvas = Framebuffer::default();
        screen::paint(&mut canvas, Default::default(), false, None);
        display
            .set_pixels(0, 0, SIZE - 1, SIZE - 1, canvas.pixels.iter().copied())
            .map_err(|err| anyhow!("GC9A01 first frame: {err:?}"))?;
        let mut lit = bluetooth::stored_light();
        backlight.set_duty(light::duty(lit, backlight.get_max_duty()))?;

        let link = Arc::new(Mutex::new(Link::default()));
        let swiper = bluetooth::start(Arc::clone(&link))?;
        confirm_boot();

        // The screen works without touch: the view can still be chosen in Waze Mod.
        let i2c = I2cDriver::new(
            peripherals.i2c0,
            pins.gpio8,
            pins.gpio9,
            &I2cConfig::new().baudrate(400.kHz().into()),
        )?;
        let mut touch_reset = PinDriver::output(pins.gpio0)?;
        touch_reset.set_low()?;
        FreeRtos::delay_ms(10);
        touch_reset.set_high()?;
        let mut touch = PinDriver::input(pins.gpio11, Pull::Up)?;
        touch.set_interrupt_type(InterruptType::NegEdge)?;
        // The interrupt callback does not allocate or call the SDK.
        unsafe { touch.subscribe(|| TOUCHED.store(true, Ordering::Release))? };
        // Apart from the picture, whose frames are too far apart to follow a quick flick.
        std::thread::Builder::new()
            .name("touch".into())
            .stack_size(6144)
            .spawn(move || watch_touch(i2c, touch, swiper))?;

        let mut last_state = None;
        let mut last_frame = None;
        let mut frames = scene::Frames::default();
        loop {
            let now = bluetooth::millis();
            let (state, reboot, changed, map) = link.lock().unwrap().snapshot(now);
            if changed {
                if let Err(err) = bluetooth::announce_services() {
                    log::warn!("Could not record the announced services: {err}");
                }
            }
            if reboot {
                unsafe { sys::esp_restart() };
            }
            if state.light != lit {
                lit = state.light;
                backlight.set_duty(light::duty(lit, backlight.get_max_duty()))?;
            }
            let frame = state
                .navigation
                .filter(|nav| {
                    state.view == View::Bike
                        && (nav.has(GUIDANCE | SPEED | LIMIT | CAMERA | HAZARD) || nav.pose.is_some())
                        && nav.maneuver != Maneuver::Arrived
                        && state.update == Update::Idle
                        && state.passkey.is_none()
                })
                .map(|nav| screen::scene_index(nav, now));
            if last_state.as_ref() != Some(&state) || last_frame != frame {
                let scene = frame.is_some_and(|index| frames.paint(state.vehicle, index, &mut canvas));
                screen::paint(&mut canvas, state.clone(), scene, map.as_deref());
                display
                    .set_pixels(0, 0, SIZE - 1, SIZE - 1, canvas.pixels.iter().copied())
                    .map_err(|err| anyhow!("GC9A01 frame: {err:?}"))?;
                last_state = Some(state);
                last_frame = frame;
            }
            FreeRtos::delay_ms(10);
        }
    }

    fn watch_touch(mut i2c: I2cDriver<'_>, mut touch: PinDriver<'_, Input>, swiper: Swiper) {
        let timeout = TickType::new_millis(20).ticks();
        FreeRtos::delay_ms(50);
        let mut chip = [0];
        let found = i2c.write_read(TOUCH, &[0xa7], &mut chip, timeout);
        log::info!("Touch chip {:02x}, {found:?}", chip[0]);
        let mut swipes = Swipes::default();
        loop {
            // An interrupt switches itself off when it fires.
            if let Err(err) = touch.enable_interrupt() {
                log::warn!("Touch stopped: {err}");
                return;
            }
            FreeRtos::delay_ms(10);
            let mut data = [0; 5];
            if TOUCHED.swap(false, Ordering::AcqRel)
                && i2c.write_read(TOUCH, &[0x02], &mut data, timeout).is_ok()
            {
                if let Some(swipe) = swipes.sample(bluetooth::millis(), data) {
                    log::info!("Swiped {swipe:?}");
                    swiper.swipe(swipe);
                }
            }
            if let Some((x, y)) = swipes.tapped(bluetooth::millis()) {
                log::info!("Tapped {x}, {y}");
                swiper.tap(x, y);
            }
        }
    }

    fn confirm_boot() {
        let mut state = 0;
        // Only a bootloader configured for rollback creates the pending-verification state.
        unsafe {
            let running = sys::esp_ota_get_running_partition();
            if !running.is_null()
                && sys::esp_ota_get_state_partition(running, &mut state) == sys::ESP_OK
                && state == sys::esp_ota_img_states_t_ESP_OTA_IMG_PENDING_VERIFY
            {
                sys::esp_ota_mark_app_valid_cancel_rollback();
            }
        }
    }
}

#[cfg(target_os = "espidf")]
fn main() -> anyhow::Result<()> {
    device::run()
}

#[cfg(not(target_os = "espidf"))]
fn main() {}
