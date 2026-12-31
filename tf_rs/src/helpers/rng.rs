//! The game's random numbers. What a command rolls (crits, spread) comes from a stream seeded
//! by its number, which these work out without touching the stream the game itself uses.

/// MD5_PseudoRandom, the seed the client and server each work out from a command's number
pub fn md5_pseudo_random(value: u32) -> u32 {
    let digest = md5_of_word(value);
    u32::from_le_bytes(digest[6..10].try_into().unwrap())
}

/// `random_seed` of the command with this number
pub fn command_seed(command_number: i32) -> i32 {
    (md5_pseudo_random(command_number as u32) & 0x7FFF_FFFF) as i32
}

/// MD5 of the four little endian bytes of `value`, which always fit in a single block
fn md5_of_word(value: u32) -> [u8; 16] {
    const SHIFTS: [[u32; 4]; 4] = [
        [7, 12, 17, 22],
        [5, 9, 14, 20],
        [4, 11, 16, 23],
        [6, 10, 15, 21],
    ];

    let mut block = [0u32; 16];
    block[0] = value;
    block[1] = 0x80;
    block[14] = 32;

    let start = [0x6745_2301u32, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476];
    let [mut a, mut b, mut c, mut d] = start;
    for (i, k) in SINES.iter().enumerate() {
        let (mix, word) = match i / 16 {
            0 => ((b & c) | (!b & d), i),
            1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
            2 => (b ^ c ^ d, (3 * i + 5) % 16),
            _ => (c ^ (b | !d), (7 * i) % 16),
        };
        let sum = a
            .wrapping_add(mix)
            .wrapping_add(*k)
            .wrapping_add(block[word]);
        (a, d, c) = (d, c, b);
        b = b.wrapping_add(sum.rotate_left(SHIFTS[i / 16][i % 4]));
    }

    let mut digest = [0; 16];
    for (out, (x, y)) in digest
        .chunks_exact_mut(4)
        .zip(start.into_iter().zip([a, b, c, d]))
    {
        out.copy_from_slice(&x.wrapping_add(y).to_le_bytes());
    }
    digest
}

/// `floor(2^32 * |sin(i + 1)|)`
const SINES: [u32; 64] = [
    0xD76A_A478,
    0xE8C7_B756,
    0x2420_70DB,
    0xC1BD_CEEE,
    0xF57C_0FAF,
    0x4787_C62A,
    0xA830_4613,
    0xFD46_9501,
    0x6980_98D8,
    0x8B44_F7AF,
    0xFFFF_5BB1,
    0x895C_D7BE,
    0x6B90_1122,
    0xFD98_7193,
    0xA679_438E,
    0x49B4_0821,
    0xF61E_2562,
    0xC040_B340,
    0x265E_5A51,
    0xE9B6_C7AA,
    0xD62F_105D,
    0x0244_1453,
    0xD8A1_E681,
    0xE7D3_FBC8,
    0x21E1_CDE6,
    0xC337_07D6,
    0xF4D5_0D87,
    0x455A_14ED,
    0xA9E3_E905,
    0xFCEF_A3F8,
    0x676F_02D9,
    0x8D2A_4C8A,
    0xFFFA_3942,
    0x8771_F681,
    0x6D9D_6122,
    0xFDE5_380C,
    0xA4BE_EA44,
    0x4BDE_CFA9,
    0xF6BB_4B60,
    0xBEBF_BC70,
    0x289B_7EC6,
    0xEAA1_27FA,
    0xD4EF_3085,
    0x0488_1D05,
    0xD9D4_D039,
    0xE6DB_99E5,
    0x1FA2_7CF8,
    0xC4AC_5665,
    0xF429_2244,
    0x432A_FF97,
    0xAB94_23A7,
    0xFC93_A039,
    0x655B_59C3,
    0x8F0C_CC92,
    0xFFEF_F47D,
    0x8584_5DD1,
    0x6FA8_7E4F,
    0xFE2C_E6E0,
    0xA301_4314,
    0x4E08_11A1,
    0xF753_7E82,
    0xBD3A_F235,
    0x2AD7_D2BB,
    0xEB86_D391,
];

const NTAB: usize = 32;
const IA: i32 = 16807;
const IM: i32 = 0x7FFF_FFFF;
const IQ: i32 = 127773;
const IR: i32 = 2836;
const NDIV: i32 = 1 + (IM - 1) / NTAB as i32;

/// CUniformRandomStream, what RandomSeed, RandomInt and RandomFloat go through
pub struct RandomStream {
    idum: i32,
    iy: i32,
    iv: [i32; NTAB],
}

impl RandomStream {
    pub fn new(seed: i32) -> Self {
        RandomStream {
            idum: if seed < 0 { seed } else { -seed },
            iy: 0,
            iv: [0; NTAB],
        }
    }

    fn step(&mut self) {
        let k = self.idum / IQ;
        self.idum = IA
            .wrapping_mul(self.idum.wrapping_sub(k.wrapping_mul(IQ)))
            .wrapping_sub(IR.wrapping_mul(k));
        if self.idum < 0 {
            self.idum = self.idum.wrapping_add(IM);
        }
    }

    fn next(&mut self) -> i32 {
        if self.idum <= 0 || self.iy == 0 {
            self.idum = self.idum.wrapping_neg().max(1);
            for j in (0..NTAB + 8).rev() {
                self.step();
                if j < NTAB {
                    self.iv[j] = self.idum;
                }
            }
            self.iy = self.iv[0];
        }
        self.step();
        let j = (self.iy / NDIV) as usize & (NTAB - 1);
        self.iy = self.iv[j];
        self.iv[j] = self.idum;
        self.iy
    }

    /// Random number in `low..high`
    pub fn float(&mut self, low: f32, high: f32) -> f32 {
        const AM: f64 = 1.0 / IM as f64;
        const RNMX: f64 = 1.0 - 1.2e-7;
        let mut fl = (AM * self.next() as f64) as f32;
        if fl as f64 > RNMX {
            fl = RNMX as f32;
        }
        fl * (high - low) + low
    }

    /// Random number in `low..=high`
    pub fn int(&mut self, low: i32, high: i32) -> i32 {
        const MAX_RANGE: u32 = 0x7FFF_FFFF;
        let range = high.wrapping_sub(low).wrapping_add(1) as u32;
        if range <= 1 || range - 1 > MAX_RANGE {
            return low;
        }
        // Drop the numbers past the last whole multiple of the range, they'd favor the low end
        let max = MAX_RANGE - (MAX_RANGE + 1) % range;
        loop {
            let n = self.next() as u32;
            if n <= max {
                return low.wrapping_add((n % range) as i32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_pseudo_random_matches_md5() {
        for (value, expected) in [
            (0, 0x2D86_3277),
            (1, 0xF70B_7539),
            (2, 0xCE9E_4160),
            (1000, 0xCA2B_FC1E),
            (123456789, 0x462D_08AE),
        ] {
            assert_eq!(md5_pseudo_random(value), expected);
        }
        assert_eq!(command_seed(1), 0x770B_7539);
    }

    /// Expected values of these come from the game's libvstdlib.so
    #[test]
    fn ints_match_vstdlib() {
        for (seed, expected, after_100) in [
            (0, [1816, 3099, 9149, 2503], 7633),
            (1, [1816, 3099, 9149, 2503], 7633),
            (-5, [5210, 8109, 553, 8553], 2226),
            (255, [9561, 7248, 7809, 6498], 2059),
            (i32::MAX, [0, 1816, 3099, 9149], 94),
            (123456, [4897, 7425, 2028, 1143], 6464),
        ] {
            let mut stream = RandomStream::new(seed);
            assert_eq!([(); 4].map(|_| stream.int(0, 9999)), expected);
            let mut stream = RandomStream::new(seed);
            for _ in 0..100 {
                stream.int(0, 9999);
            }
            assert_eq!(stream.int(0, 9999), after_100);
        }
    }

    #[test]
    fn int_rejects_the_uneven_end() {
        let mut stream = RandomStream::new(42);
        assert_eq!(
            [(); 6].map(|_| stream.int(0, 0x5FFF_FFFF)),
            [
                1013554273, 1157513875, 1582736250, 404315618, 1139130650, 168218361
            ]
        );
        assert_eq!(stream.int(7, 7), 7);
        assert_eq!(stream.int(-10, 10), 1);
    }

    #[test]
    fn floats_match_vstdlib() {
        for (seed, expected) in [
            (0, [0xBDAC0888, 0xBED0E9FA, 0x3E83483C, 0x3CF34DE0u32]),
            (-5, [0xBEA77ED2, 0x3E38BD40, 0x3ED58B48, 0x3ED5C3EC]),
            (255, [0x3E4DB3A4, 0x3EED1340, 0xBE1CFDB2, 0xBED71FBC]),
            (i32::MAX, [0xBF000000, 0xBDAC0888, 0xBED0E9FA, 0x3E83483C]),
            (123456, [0x3ED7A5E0, 0x3E07A878, 0xBED9758B, 0xBDB24560]),
        ] {
            let mut stream = RandomStream::new(seed);
            assert_eq!([(); 4].map(|_| stream.float(-0.5, 0.5).to_bits()), expected);
        }
    }
}
