use crate::screen::{Framebuffer, SIZE};
use embedded_graphics::pixelcolor::{raw::{RawData, RawU16}, Rgb565};
use miniz_oxide::inflate::{
    core::{
        decompress,
        inflate_flags::{TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF},
        DecompressorOxide,
    },
    TINFLStatus,
};

/// 64 frames of the bare road, then for each vehicle 64 patches: left, top, width, height and the
/// zlib data to XOR over the road there.
const FRAMES: &[u8] = include_bytes!("../assets/vehicle-frames.dat");
const FRAME_COUNT: usize = 64;
const INDEX_SIZE: usize = (FRAME_COUNT * (1 + Vehicle::COUNT) + 1) * 4;
const FRAME_BYTES: usize = SIZE as usize * SIZE as usize * 2;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Vehicle {
    #[default]
    Motorcycle,
    Car,
    Taxi,
}

impl Vehicle {
    pub const COUNT: usize = 3;

    /// The byte the phone sends and the board stores.
    pub fn from_wire(value: u8) -> Option<Self> {
        [Self::Motorcycle, Self::Car, Self::Taxi].into_iter().find(|vehicle| *vehicle as u8 == value)
    }
}

fn stored(index: usize) -> Option<&'static [u8]> {
    let offset = |i: usize| u32::from_le_bytes(FRAMES[i * 4..i * 4 + 4].try_into().unwrap()) as usize + INDEX_SIZE;
    FRAMES.get(offset(index)..offset(index + 1))
}

/// The decoder passes over the stack once on its way to the heap. Never inlined, so that room is
/// given back at once instead of being added to the caller's frame.
#[inline(never)]
pub fn new_decoder() -> Box<DecompressorOxide> {
    Box::default()
}

/// Unpacks zlib data that must fill `out` exactly. The decoder is about 10 KB, so it is kept on the
/// heap and reused: building one per call overflows the ESP32 task stacks.
pub fn inflate(decoder: &mut DecompressorOxide, data: &[u8], out: &mut [u8]) -> bool {
    decoder.init();
    let (status, consumed, written) = decompress(
        decoder,
        data,
        out,
        0,
        TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
    );
    status == TINFLStatus::Done && consumed == data.len() && written == out.len()
}

pub struct Frames {
    decoder: Box<DecompressorOxide>,
    pixels: Vec<u8>,
}

impl Default for Frames {
    fn default() -> Self {
        Self {
            decoder: new_decoder(),
            pixels: vec![0; FRAME_BYTES],
        }
    }
}

impl Frames {
    pub fn paint(&mut self, vehicle: Vehicle, index: usize, canvas: &mut Framebuffer) -> bool {
        if index >= FRAME_COUNT {
            return false;
        }
        let road = stored(index);
        if !road.is_some_and(|road| inflate(&mut self.decoder, road, &mut self.pixels)) {
            return false;
        }
        let colors = |bytes: &[u8]| u16::from_le_bytes([bytes[0], bytes[1]]);
        for (pixel, bytes) in canvas.pixels.iter_mut().zip(self.pixels.chunks_exact(2)) {
            *pixel = Rgb565::from(RawU16::new(colors(bytes)));
        }
        let Some([left, top, width, height, patch @ ..]) = stored(FRAME_COUNT * (1 + vehicle as usize) + index) else {
            return false;
        };
        let [left, top, width, height] = [*left, *top, *width, *height].map(usize::from);
        let size = usize::from(SIZE);
        if left + width > size || top + height > size {
            return false;
        }
        let bytes = &mut self.pixels[..width * height * 2];
        if !inflate(&mut self.decoder, patch, bytes) {
            return false;
        }
        for (row, bytes) in bytes.chunks_exact(width * 2).enumerate() {
            let start = (top + row) * size + left;
            for (pixel, bytes) in canvas.pixels[start..start + width].iter_mut().zip(bytes.chunks_exact(2)) {
                *pixel = Rgb565::from(RawU16::new(RawU16::from(*pixel).into_inner() ^ colors(bytes)));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_all_three_js_frames() {
        let mut canvas = Framebuffer::default();
        let mut frames = Frames::default();
        for index in 0..FRAME_COUNT {
            let mut shown = vec![];
            for vehicle in [Vehicle::Motorcycle, Vehicle::Car, Vehicle::Taxi] {
                assert!(frames.paint(vehicle, index, &mut canvas), "{vehicle:?} {index}");
                shown.push(canvas.pixels.to_vec());
            }
            assert!(shown[0] != shown[1] && shown[1] != shown[2] && shown[0] != shown[2]);
        }
        assert_eq!([0, 1, 2, 3].map(Vehicle::from_wire), [Some(Vehicle::Motorcycle), Some(Vehicle::Car), Some(Vehicle::Taxi), None]);
        assert!(!frames.paint(Vehicle::Car, FRAME_COUNT, &mut canvas));
    }
}
