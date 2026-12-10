/// A house's dice: SplitMix64, seeded from the town's seed and a salt (the house's first
/// module), so a house keeps its looks when other houses change.
#[derive(Clone, Debug)]
pub struct Dice {
    state: u64,
}

impl Dice {
    pub fn new(seed: u64, salt: [i32; 3]) -> Self {
        let mut state = seed ^ 0x9e37_79b9_7f4a_7c15;
        for part in salt {
            state = mix(state ^ (part as u32 as u64));
        }
        Dice { state }
    }

    /// The dice after `times` rerolls: the same dice for 0, others for every other count.
    pub fn rerolled(mut self, times: u64) -> Self {
        if times != 0 {
            self.state = mix(self.state ^ mix(times));
        }
        self
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        mix(self.state)
    }

    /// `true` with probability `p`.
    pub fn chance(&mut self, p: f64) -> bool {
        ((self.next_u64() >> 11) as f64 / (1u64 << 53) as f64) < p
    }

    /// One of `options`, by weight.
    pub fn pick<T: Copy>(&mut self, options: &[(T, u32)]) -> T {
        let total: u64 = options.iter().map(|&(_, w)| w as u64).sum();
        let mut roll = self.next_u64() % total.max(1);
        for &(value, weight) in options {
            if roll < weight as u64 {
                return value;
            }
            roll -= weight as u64;
        }
        options[0].0
    }
}

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_and_salt_roll_the_same_and_others_differ() {
        let rolls = |seed, salt| {
            let mut d = Dice::new(seed, salt);
            (0..8).map(|_| d.next_u64()).collect::<Vec<_>>()
        };
        assert_eq!(rolls(1, [0, 0, 0]), rolls(1, [0, 0, 0]));
        assert_ne!(rolls(1, [0, 0, 0]), rolls(2, [0, 0, 0]));
        assert_ne!(rolls(1, [0, 0, 0]), rolls(1, [1, 0, 0]));
    }

    #[test]
    fn picks_follow_their_weights() {
        let mut d = Dice::new(7, [3, 0, 3]);
        let mut counts = [0u32; 2];
        for _ in 0..10_000 {
            counts[d.pick(&[(0usize, 1), (1, 3)])] += 1;
        }
        let share = counts[1] as f64 / 10_000.0;
        assert!((share - 0.75).abs() < 0.03, "{share}");
    }
}
