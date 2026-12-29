//! A north-up square of the real map, sent by the phone, tilted and scrolled under the rider.
use crate::navigation::MapPose;
use crate::scene::inflate;
use miniz_oxide::inflate::core::DecompressorOxide;

pub const SIZE: usize = 448;
pub const METERS_PER_PIXEL: f32 = 1.0;
/// Largest compressed patch worth collecting; city patches are 8 to 20 KB.
const MAX_BYTES: usize = 48 * 1024;
const LEVELS: usize = 3;
/// Land, green, water, building, alley, street, middle road, main road, road edge, building edge,
/// built-up land, ground grid; the rest is unused and shown as land.
const COLORS: [u16; 16] = {
    const LAND: u16 = rgb(0x18, 0x26, 0x34);
    let mut colors = [LAND; 16];
    colors[1] = rgb(0x20, 0x44, 0x34);
    colors[2] = rgb(0x12, 0x40, 0x66);
    colors[3] = rgb(0x2c, 0x3e, 0x50);
    colors[4] = rgb(0x48, 0x5a, 0x6c);
    colors[5] = rgb(0x5a, 0x6e, 0x84);
    colors[6] = rgb(0x6e, 0x84, 0x9a);
    colors[7] = rgb(0x86, 0x9a, 0xb0);
    colors[8] = rgb(0x0e, 0x18, 0x22);
    colors[9] = rgb(0x40, 0x56, 0x6c);
    colors[10] = rgb(0x1e, 0x2e, 0x3e);
    colors[11] = rgb(0x2c, 0x40, 0x54);
    colors
};

const fn rgb(r: u16, g: u16, b: u16) -> u16 {
    (r >> 3) << 11 | (g >> 2) << 5 | b >> 3
}

/// Collects the chunks of one patch: id, chunk index, chunk count, then zlib bytes.
#[derive(Default)]
pub struct Assembler {
    id: u8,
    count: u8,
    next: u8,
    bytes: Vec<u8>,
}

impl Assembler {
    /// Takes the next chunk; returns the patch id and its bytes after the last one.
    pub fn push(&mut self, chunk: &[u8]) -> Option<(u8, Vec<u8>)> {
        let [id, index, count, data @ ..] = chunk else {
            return None;
        };
        if *index == 0 {
            *self = Self {
                id: *id,
                count: *count,
                ..Self::default()
            };
        }
        if *id != self.id
            || *count != self.count
            || *index != self.next
            || *index >= *count
            || self.bytes.len() + data.len() > MAX_BYTES
        {
            *self = Self::default();
            return None;
        }
        self.bytes.extend_from_slice(data);
        self.next += 1;
        (self.next == self.count).then(|| (self.id, std::mem::take(self).bytes))
    }
}

/// A patch as colours, with halved copies so that distant ground does not shimmer.
pub struct MapTexture {
    id: u8,
    levels: [Vec<u16>; LEVELS],
    /// How tall the house on each pixel is, in eighths of a metre. 0 in the open.
    houses: Vec<u8>,
}

/// The houses as the rider sees them.
pub struct Houses<'a> {
    tall: &'a [u8],
    at: (f32, f32),
    sin: f32,
    cos: f32,
}

impl Houses<'_> {
    /// The height in metres of the house at a place given as metres right and ahead, 0 in the open.
    /// Outlines run smoothly between the pixels of the map.
    #[inline]
    pub fn house(&self, right: f32, ahead: f32) -> f32 {
        let u = self.at.0 + (ahead * self.sin + right * self.cos) / METERS_PER_PIXEL - 0.5;
        let v = self.at.1 + (right * self.sin - ahead * self.cos) / METERS_PER_PIXEL - 0.5;
        if u < 0.0 || v < 0.0 {
            return 0.0;
        }
        let (x, y) = (u as usize, v as usize);
        if x >= SIZE - 1 || y >= SIZE - 1 {
            return 0.0;
        }
        let at = y * SIZE + x;
        let four = [self.tall[at], self.tall[at + 1], self.tall[at + SIZE], self.tall[at + SIZE + 1]];
        if four == [0; 4] {
            return 0.0;
        }
        let tallest = f32::from(four.into_iter().max().unwrap()) / 8.0;
        if four.iter().all(|&tall| tall != 0) {
            return tallest;
        }
        let (fu, fv) = (u - x as f32, v - y as f32);
        let part = |i: usize| f32::from(u8::from(four[i] != 0));
        let cover = (part(0) * (1.0 - fu) + part(1) * fu) * (1.0 - fv) + (part(2) * (1.0 - fu) + part(3) * fu) * fv;
        if cover >= 0.5 { tallest } else { 0.0 }
    }
}

/// Spreads RGB565 so the three channels can be weighted in one multiplication.
fn spread(color: u16) -> u32 {
    let color = u32::from(color);
    (color | color << 16) & 0x07e0_f81f
}

fn pack(color: u32) -> u16 {
    let color = color & 0x07e0_f81f;
    (color | color >> 16) as u16
}

impl MapTexture {
    pub fn decode(id: u8, data: &[u8], decoder: &mut DecompressorOxide) -> Option<Self> {
        let mut packed = vec![0; SIZE * SIZE / 2];
        if !inflate(decoder, data, &mut packed) {
            return None;
        }
        let mut full = Vec::with_capacity(SIZE * SIZE);
        for &byte in &packed {
            full.push(COLORS[usize::from(byte >> 4)]);
            full.push(COLORS[usize::from(byte & 15)]);
        }
        let full = Self::soften(&full);
        let half = Self::halve(&full, SIZE);
        let quarter = Self::halve(&half, SIZE / 2);
        Some(Self {
            id,
            levels: [full, half, quarter],
            houses: Self::raise(&packed),
        })
    }

    /// Gives every footprint a height. The map says nothing about it, so larger houses simply stand
    /// a little taller: between 4 and 10 m, and the same again on the next patch.
    fn raise(packed: &[u8]) -> Vec<u8> {
        const LOWEST: u8 = 4 * 8;
        let kind = |at: usize| if at & 1 == 0 { packed[at / 2] >> 4 } else { packed[at / 2] & 15 };
        let around = |at: usize| {
            let (x, y) = (at % SIZE, at / SIZE);
            [(x > 0).then(|| at - 1), (x + 1 < SIZE).then_some(at + 1), (y > 0).then(|| at - SIZE), (y + 1 < SIZE).then_some(at + SIZE)]
        };
        let mut tall = vec![0; SIZE * SIZE];
        let mut house: Vec<u32> = Vec::new();
        for start in 0..SIZE * SIZE {
            if kind(start) != 3 || tall[start] != 0 {
                continue;
            }
            house.clear();
            house.push(start as u32);
            tall[start] = LOWEST;
            let mut done = 0;
            while let Some(&at) = house.get(done) {
                done += 1;
                for next in around(at as usize).into_iter().flatten() {
                    if kind(next) == 3 && tall[next] == 0 {
                        tall[next] = LOWEST;
                        house.push(next as u32);
                    }
                }
            }
            let across = (house.len() as f32).sqrt() * METERS_PER_PIXEL;
            let height = LOWEST + (((across - 6.0) / 24.0).clamp(0.0, 1.0) * 48.0) as u8;
            for &at in &house {
                tall[at as usize] = height;
            }
        }
        // The outline belongs to the house it runs around.
        for at in 0..SIZE * SIZE {
            if kind(at) == 9 {
                let next = around(at).into_iter().flatten().filter(|&next| kind(next) == 3).map(|next| tall[next]).max();
                tall[at] = next.unwrap_or(LOWEST);
            }
        }
        tall
    }

    pub fn view(&self, pose: MapPose, travelled: f32) -> Houses<'_> {
        let (sin, cos) = pose.heading().sin_cos();
        let (x, y) = pose.position();
        Houses { tall: &self.houses, at: (x + travelled * sin / METERS_PER_PIXEL, y - travelled * cos / METERS_PER_PIXEL), sin, cos }
    }

    /// A 1-2-1 blur both ways: the phone sends hard-edged kinds, which would show as stairs.
    fn soften(source: &[u16]) -> Vec<u16> {
        let blur = |a: u16, b: u16, c: u16| pack((spread(a) + 2 * spread(b) + spread(c)) >> 2);
        let mut across = source.to_vec();
        for (row, out) in source.chunks_exact(SIZE).zip(across.chunks_exact_mut(SIZE)) {
            for (near, out) in row.windows(3).zip(&mut out[1..]) {
                *out = blur(near[0], near[1], near[2]);
            }
        }
        let mut result = across.clone();
        for (i, out) in result
            .iter_mut()
            .enumerate()
            .take(SIZE * (SIZE - 1))
            .skip(SIZE)
        {
            *out = blur(across[i - SIZE], across[i], across[i + SIZE]);
        }
        result
    }

    fn halve(source: &[u16], size: usize) -> Vec<u16> {
        let mut result = Vec::with_capacity(source.len() / 4);
        for rows in source.chunks_exact(size * 2) {
            let (top, bottom) = rows.split_at(size);
            for (a, b) in top.chunks_exact(2).zip(bottom.chunks_exact(2)) {
                let sum = spread(a[0]) + spread(a[1]) + spread(b[0]) + spread(b[1]);
                result.push(pack(sum >> 2));
            }
        }
        result
    }

    pub fn id(&self) -> u8 {
        self.id
    }

    /// One screen row. `forward` is metres ahead of the rider, `step` metres between pixels, and
    /// `depth_step` the metres of ground to the next row, which picks the level of detail.
    /// `alpha` (0..=32) fades the map into `far`. Pixels outside the patch are left alone.
    pub fn row(
        &self,
        pose: MapPose,
        forward: f32,
        step: f32,
        depth_step: f32,
        alpha: u32,
        far: u16,
        out: &mut [u16],
    ) {
        let footprint = (step * depth_step).sqrt() / METERS_PER_PIXEL;
        let level = if footprint < 1.4 {
            0
        } else if footprint < 2.8 {
            1
        } else {
            2
        };
        let size = (SIZE >> level) as i32;
        let texels = &self.levels[level];
        let scale = 65536.0 / (1 << level) as f32;
        let (sin, cos) = pose.heading().sin_cos();
        let (x, y) = pose.position();
        let left = -(out.len() as f32) / 2.0 + 0.5;
        let across = step / METERS_PER_PIXEL;
        let ahead = forward / METERS_PER_PIXEL;
        // Texel centres sit at .5, hence the half-pixel shift.
        let mut u = ((x + ahead * sin + left * across * cos) * scale) as i32 - 0x8000;
        let mut v = ((y - ahead * cos + left * across * sin) * scale) as i32 - 0x8000;
        let (du, dv) = ((across * cos * scale) as i32, (across * sin * scale) as i32);
        let far = spread(far) * (32 - alpha);
        for pixel in out {
            let (tx, ty) = (u >> 16, v >> 16);
            if tx >= 0 && ty >= 0 && tx < size - 1 && ty < size - 1 {
                let at = (ty * size + tx) as usize;
                let (a, b) = (texels[at], texels[at + 1]);
                let (c, d) = (texels[at + size as usize], texels[at + size as usize + 1]);
                let color = if a == b && a == c && a == d {
                    spread(a)
                } else {
                    let (fx, fy) = ((u as u32 >> 11) & 31, (v as u32 >> 11) & 31);
                    let mix = |p: u32, q: u32, t: u32| ((p * (32 - t) + q * t) >> 5) & 0x07e0_f81f;
                    mix(
                        mix(spread(a), spread(b), fx),
                        mix(spread(c), spread(d), fx),
                        fy,
                    )
                };
                *pixel = pack((color * alpha + far) >> 5);
            }
            u += du;
            v += dv;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::compress_to_vec_zlib;

    #[test]
    fn collects_chunks_in_order_only() {
        let mut parts = Assembler::default();
        assert!(parts.push(&[9, 0, 2, 1, 2]).is_none());
        assert_eq!(parts.push(&[9, 1, 2, 3]), Some((9, vec![1, 2, 3])));
        // A lost chunk or a mixed-in id drops the patch, and a new first chunk starts over.
        parts.push(&[9, 0, 3, 1]);
        assert!(parts.push(&[9, 2, 3, 1]).is_none());
        assert!(parts.push(&[9, 1, 3, 1]).is_none());
        parts.push(&[4, 0, 2, 1]);
        assert!(parts.push(&[5, 1, 2, 1]).is_none());
        assert_eq!(parts.push(&[4, 0, 1, 7]), Some((4, vec![7])));
        assert!(parts.push(&[]).is_none());
        assert!(parts.push(&[1, 0, 0]).is_none());
    }

    #[test]
    fn turns_the_patch_so_the_heading_points_up() {
        // Water in the north half, a main road in the south half.
        let mut packed = vec![0x22; SIZE * SIZE / 4];
        packed.resize(SIZE * SIZE / 2, 0x77);
        let mut decoder = DecompressorOxide::new();
        let map = MapTexture::decode(1, &compress_to_vec_zlib(&packed, 6), &mut decoder).unwrap();
        let sample = |degrees: f32, forward: f32| {
            let pose = MapPose::new(1, (224.0, 224.0), degrees.to_radians());
            let mut out = [0u16; 41];
            map.row(pose, forward, 1.0, 1.0, 32, 0, &mut out);
            (out[0], out[40])
        };
        assert_eq!(sample(0.0, 30.0), (COLORS[2], COLORS[2]));
        assert_eq!(sample(180.0, 30.0), (COLORS[7], COLORS[7]));
        // Heading east: north is on the left.
        assert_eq!(sample(90.0, 30.0), (COLORS[2], COLORS[7]));
        // Outside the patch nothing is drawn.
        assert_eq!(sample(0.0, 400.0), (0, 0));
    }

    #[test]
    fn rejects_broken_patches() {
        let mut decoder = DecompressorOxide::new();
        assert!(MapTexture::decode(1, b"nonsense", &mut decoder).is_none());
        assert!(MapTexture::decode(1, &compress_to_vec_zlib(&[0; 100], 6), &mut decoder).is_none());
        assert!(MapTexture::decode(
            1,
            &compress_to_vec_zlib(&vec![0; SIZE * SIZE], 6),
            &mut decoder
        )
        .is_none());
    }
}
