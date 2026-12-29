use miniz_oxide::inflate::{
    core::{
        decompress,
        inflate_flags::{TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF},
        DecompressorOxide,
    },
    TINFLStatus,
};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_vehicle_from_the_wire() {
        assert_eq!([0, 1, 2, 3].map(Vehicle::from_wire), [Some(Vehicle::Motorcycle), Some(Vehicle::Car), Some(Vehicle::Taxi), None]);
    }
}
