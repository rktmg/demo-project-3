//! `std::mt19937` and the two distributions the original's MIDI operations use, as libstdc++ (GCC 13) implements them:
//! `uniform_real_distribution<double>` (generate_canonical with two 32-bit draws) and `uniform_int_distribution<int>`
//! (Lemire's nearly divisionless method). The original's random operations (humanize, random velocity, random arpeggio) give
//! these exact sequences when built with libstdc++; other standard libraries differ, so the original itself is not
//! reproducible across compilers there. Verified against the reference output `tests/fixtures/ops_out.txt`, which was produced by a
//! g++ build of the JUCE sources at development time (`tests/ops_reference.rs`).

pub struct Mt19937 {
    mt: [u32; 624],
    idx: usize,
}

impl Mt19937 {
    pub fn new(seed: u32) -> Mt19937 {
        let mut mt = [0u32; 624];
        mt[0] = seed;
        for i in 1..624 {
            mt[i] = 1812433253u32
                .wrapping_mul(mt[i - 1] ^ (mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        Mt19937 { mt, idx: 624 }
    }

    fn twist(&mut self) {
        for i in 0..624 {
            let y = (self.mt[i] & 0x8000_0000) | (self.mt[(i + 1) % 624] & 0x7fff_ffff);
            let mut v = self.mt[(i + 397) % 624] ^ (y >> 1);
            if y & 1 != 0 {
                v ^= 0x9908_b0df;
            }
            self.mt[i] = v;
        }
        self.idx = 0;
    }

    pub fn next_u32(&mut self) -> u32 {
        if self.idx >= 624 {
            self.twist();
        }
        let mut y = self.mt[self.idx];
        self.idx += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    /// `std::uniform_real_distribution<double>(a, b)(rng)`
    pub fn uniform_real(&mut self, a: f64, b: f64) -> f64 {
        let r = 4294967296.0f64;
        let mut sum = self.next_u32() as f64;
        sum += self.next_u32() as f64 * r;
        let mut ret = sum / (r * r);
        if ret >= 1.0 {
            ret = f64::from_bits(1.0f64.to_bits() - 1);
        }
        ret * (b - a) + a
    }

    /// `std::uniform_int_distribution<int>(lo, hi)(rng)` (needs `lo <= hi`).
    pub fn uniform_int(&mut self, lo: i32, hi: i32) -> i32 {
        let urange = (hi as i64 - lo as i64) as u64;
        // mt19937 produces exactly 32 bits, so the range is always smaller than the generator's range here
        let range = (urange + 1) as u32;
        let mut product = self.next_u32() as u64 * range as u64;
        let mut low = product as u32;
        if low < range {
            let threshold = range.wrapping_neg() % range;
            while low < threshold {
                product = self.next_u32() as u64 * range as u64;
                low = product as u32;
            }
        }
        ((product >> 32) as i64 + lo as i64) as i32
    }
}
