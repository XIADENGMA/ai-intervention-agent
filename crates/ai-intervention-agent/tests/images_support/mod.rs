//! Bytes that look like a compressed image, for the tests of the scan of uploads.
//!
//! The generator is splitmix64. `tools/golden/vectors/images_scan.py` writes the same one, so a
//! vector can name a seed in place of 300 KiB of bytes. Python's own generator has no copy in
//! Rust, which is why the Python tests could not be replayed with their seeds.

/// A splitmix64 stream. Each number gives eight bytes, least significant first.
pub struct SplitMix {
    state: u64,
}

impl SplitMix {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Fills `buffer`. A number that only half fits gives its first bytes and the rest is lost,
    /// as the recorder cuts its output to the length it wants.
    pub fn fill(&mut self, buffer: &mut [u8]) {
        for chunk in buffer.chunks_mut(8) {
            let bytes = self.next_u64().to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
    }

    pub fn bytes(&mut self, count: usize) -> Vec<u8> {
        let mut out = vec![0; count];
        self.fill(&mut out);
        out
    }
}
