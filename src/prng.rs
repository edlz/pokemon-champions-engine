//! Deterministic PRNG over `StdRng`. The `Sodium` / `Gen5` seed variants are folded to a
//! single `u64`; the underlying sequence is not bit-compatible with their historical
//! generators.

use rand::rngs::StdRng;
use rand::{Rng as _, RngCore, SeedableRng};

pub struct Prng {
    pub starting_seed: PrngSeed,
    rng: StdRng,
}

#[derive(Clone, Debug)]
pub enum PrngSeed {
    Sodium(Vec<u8>),
    Gen5([u16; 4]),
    U64(u64),
}

impl PrngSeed {
    /// Sodium folds bytes 0..8 little-endian; Gen5 packs the four 16-bit limbs big-endian.
    fn as_u64(&self) -> u64 {
        match self {
            PrngSeed::Sodium(bytes) => {
                let mut s = 0u64;
                for (i, b) in bytes.iter().take(8).enumerate() {
                    s |= (*b as u64) << (i * 8);
                }
                s
            }
            PrngSeed::Gen5([a, b, c, d]) => {
                ((*a as u64) << 48)
                    | ((*b as u64) << 32)
                    | ((*c as u64) << 16)
                    | (*d as u64)
            }
            PrngSeed::U64(s) => *s,
        }
    }

    pub fn to_string(&self) -> String {
        match self {
            PrngSeed::Sodium(bytes) => {
                let hex: String = bytes.iter().map(|b| format!("{:02x}", b)).collect();
                format!("sodium,{}", hex)
            }
            PrngSeed::Gen5(seed) => {
                format!("{},{},{},{}", seed[0], seed[1], seed[2], seed[3])
            }
            PrngSeed::U64(s) => format!("u64,{:016x}", s),
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        if let Some(hex) = s.strip_prefix("sodium,") {
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
                .collect();
            Some(PrngSeed::Sodium(bytes))
        } else if let Some(hex) = s.strip_prefix("u64,") {
            u64::from_str_radix(hex, 16).ok().map(PrngSeed::U64)
        } else {
            let parts: Vec<&str> = s.split(',').collect();
            if parts.len() == 4 {
                let seed: Option<Vec<u16>> = parts.iter().map(|p| p.parse().ok()).collect();
                seed.map(|s| PrngSeed::Gen5([s[0], s[1], s[2], s[3]]))
            } else {
                None
            }
        }
    }
}

impl Prng {
    pub fn new(seed: PrngSeed) -> Self {
        let starting_seed = seed.clone();
        let rng = StdRng::seed_from_u64(seed.as_u64());
        Prng { starting_seed, rng }
    }

    pub fn new_random() -> Self {
        Prng::new(PrngSeed::U64(rand::thread_rng().gen()))
    }

    pub fn get_seed(&self) -> PrngSeed {
        self.starting_seed.clone()
    }

    /// Float in `[0, 1)`.
    pub fn random_float(&mut self) -> f64 {
        self.rng.gen::<f64>()
    }

    /// Integer in `[0, max)`. Panics if `max == 0`.
    pub fn random(&mut self, max: u32) -> u32 {
        self.rng.gen_range(0..max)
    }

    pub fn random_range(&mut self, min: u32, max: u32) -> u32 {
        self.rng.gen_range(min..max)
    }

    pub fn random_chance(&mut self, numerator: u32, denominator: u32) -> bool {
        self.random(denominator) < numerator
    }

    pub fn sample<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        assert!(!items.is_empty(), "Cannot sample an empty slice");
        let index = self.random(items.len() as u32) as usize;
        &items[index]
    }

    /// Fisher-Yates shuffle over `[start, end)`.
    pub fn shuffle<T>(&mut self, items: &mut [T], start: usize, end: usize) {
        let mut i = start;
        while i < end.saturating_sub(1) {
            let next = self.random_range(i as u32, end as u32) as usize;
            if i != next {
                items.swap(i, next);
            }
            i += 1;
        }
    }

    pub fn shuffle_all<T>(&mut self, items: &mut [T]) {
        let len = items.len();
        self.shuffle(items, 0, len);
    }
}

impl Prng {
    pub fn next_u64(&mut self) -> u64 {
        self.rng.next_u64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_seed() -> PrngSeed {
        PrngSeed::from_str("sodium,00000001000000020000000300000004").unwrap()
    }

    #[test]
    fn same_seed_same_sequence() {
        let mut a = Prng::new(test_seed());
        let mut b = Prng::new(test_seed());
        for _ in 0..100 {
            assert_eq!(a.random_float(), b.random_float());
        }
    }

    #[test]
    fn random_chance_0_1_always_false() {
        let mut p = Prng::new(test_seed());
        for _ in 0..100 {
            assert!(!p.random_chance(0, 1));
        }
    }

    #[test]
    fn random_chance_1_1_always_true() {
        let mut p = Prng::new(test_seed());
        for _ in 0..100 {
            assert!(p.random_chance(1, 1));
        }
    }

    #[test]
    fn random_chance_1_2_balanced() {
        let mut p = Prng::new(test_seed());
        let mut t = 0;
        for _ in 0..1000 {
            if p.random_chance(1, 2) {
                t += 1;
            }
        }
        assert!((400..=600).contains(&t), "got {t} of 1000");
    }

    #[test]
    fn random_chance_217_256_skewed() {
        let mut p = Prng::new(test_seed());
        let mut t = 0;
        for _ in 0..1000 {
            if p.random_chance(217, 256) {
                t += 1;
            }
        }
        let pct = t * 100 / 1000;
        assert!((78..=92).contains(&pct), "got {pct}% (217/256 ≈ 84.7%)");
    }

    #[test]
    fn random_chance_matches_random_lt() {
        let mut a = Prng::new(test_seed());
        let mut b = Prng::new(test_seed());
        for _ in 0..100 {
            assert_eq!(a.random_chance(217, 256), b.random(256) < 217);
        }
    }

    #[test]
    #[should_panic(expected = "Cannot sample an empty slice")]
    fn sample_empty_panics() {
        let mut p = Prng::new(test_seed());
        let items: Vec<i32> = vec![];
        p.sample(&items);
    }

    #[test]
    fn sample_single_item() {
        let mut p = Prng::new(test_seed());
        for _ in 0..10 {
            assert_eq!(*p.sample(&[42]), 42);
        }
    }

    #[test]
    fn sample_balanced_over_5() {
        let items = ['a', 'b', 'c', 'd', 'e'];
        let mut counts = [0u32; 5];
        let mut p = Prng::new(test_seed());
        for _ in 0..5000 {
            let s = *p.sample(&items);
            counts[items.iter().position(|&c| c == s).unwrap()] += 1;
        }
        for c in counts {
            assert!((850..=1150).contains(&c), "count {c} too far from 1000");
        }
    }

    #[test]
    fn random_range_in_bounds() {
        let mut p = Prng::new_random();
        for _ in 0..1000 {
            let v = p.random_range(10, 20);
            assert!((10..20).contains(&v));
        }
    }

    #[test]
    fn seed_roundtrip_sodium() {
        let s = PrngSeed::Sodium(vec![0xAB, 0xCD, 0xEF, 0x01]);
        assert_eq!(s.to_string(), PrngSeed::from_str(&s.to_string()).unwrap().to_string());
    }

    #[test]
    fn seed_roundtrip_gen5() {
        let s = PrngSeed::Gen5([1000, 2000, 3000, 4000]);
        assert_eq!(s.to_string(), PrngSeed::from_str(&s.to_string()).unwrap().to_string());
    }

    #[test]
    fn shuffle_is_permutation() {
        let mut p = Prng::new(test_seed());
        let mut items = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        let original = items;
        p.shuffle_all(&mut items);
        let mut a = items;
        let mut b = original;
        a.sort();
        b.sort();
        assert_eq!(a, b);
    }

    #[test]
    fn shuffle_is_deterministic() {
        let mut a = Prng::new(test_seed());
        let mut b = Prng::new(test_seed());
        let mut x = [1, 2, 3, 4, 5];
        let mut y = [1, 2, 3, 4, 5];
        a.shuffle_all(&mut x);
        b.shuffle_all(&mut y);
        assert_eq!(x, y);
    }
}
