//! Sampling, drawing, playback, and the files that must be refused.
mod motion;
mod scene;
mod world;

const TRIANGLE: &str = "[[0,0,0],[1,0,0],[0,1,0]]";

fn world(entities: &str) -> String {
    format!("{{\"format\":\"holorune.world/1\",\"world\":{{\"entities\":{{{entities}}}}}}}")
}

/// A small deterministic generator for randomised tests.
struct Dice(u64);

impl Dice {
    /// A number in `low..=high`.
    fn roll(&mut self, low: u64, high: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        low + self.0 % (high - low + 1)
    }
}
