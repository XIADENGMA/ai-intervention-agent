//! The two random draws of the manager, behind a trait so that a test can script them.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

/// Where the manager gets its randomness: the tail of an event id and the jitter of a retry.
pub trait Entropy: Send + Sync {
    /// Eight lower-case hex digits, like `uuid.uuid4().hex[:8]`.
    fn event_suffix(&self) -> String;

    /// A float from 0 up to but not including 1, like `random.random()`.
    fn unit(&self) -> f64;
}

/// Randomness from the operating system.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemEntropy;

impl Entropy for SystemEntropy {
    fn event_suffix(&self) -> String {
        format!("{:08x}", random_u64() >> 32)
    }

    fn unit(&self) -> f64 {
        (random_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The random source of the system. If it fails, the keyed hasher of the standard library gives
/// numbers that are as good as these two uses need: neither one guards a secret.
fn random_u64() -> u64 {
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_ok() {
        return u64::from_le_bytes(bytes);
    }
    RandomState::new().build_hasher().finish()
}
