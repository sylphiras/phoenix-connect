//! Snowflake ids: 42 bits of milliseconds since the Phoenix epoch,
//! 10 bits of worker id, 12 bits of sequence. Sorted by creation time.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// 2026-01-01T00:00:00Z
pub const PHOENIX_EPOCH_MS: u64 = 1_767_225_600_000;

pub struct IdGen {
    worker: u64,
    last: AtomicU64,
}

impl IdGen {
    pub fn new(worker: u64) -> Self {
        Self {
            worker: worker & 0x3ff,
            last: AtomicU64::new(0),
        }
    }

    /// This node's worker id (0-1023).
    pub fn worker(&self) -> u64 {
        self.worker
    }

    pub fn next(&self) -> u64 {
        loop {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64;
            let ms = now.saturating_sub(PHOENIX_EPOCH_MS);
            let base = (ms << 22) | (self.worker << 12);
            let prev = self.last.load(Ordering::SeqCst);
            // Same millisecond (or clock went back): bump the sequence.
            let candidate = if base > prev { base } else { prev + 1 };
            if self
                .last
                .compare_exchange(prev, candidate, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                return candidate;
            }
        }
    }
}

/// Ids go over JSON as strings, because JavaScript numbers lose precision past 2^53.
pub mod as_string {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&v.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Either {
            S(String),
            N(u64),
        }
        match Either::deserialize(d)? {
            Either::S(s) => s.parse().map_err(serde::de::Error::custom),
            Either::N(n) => Ok(n),
        }
    }
}

pub mod opt_string {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &Option<u64>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(v) => s.serialize_str(&v.to_string()),
            None => s.serialize_none(),
        }
    }

    #[allow(dead_code)]
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Either {
            S(String),
            N(u64),
        }
        match Option::<Either>::deserialize(d)? {
            None => Ok(None),
            Some(Either::S(s)) => s.parse().map(Some).map_err(serde::de::Error::custom),
            Some(Either::N(n)) => Ok(Some(n)),
        }
    }
}

pub fn parse(s: &str) -> Option<u64> {
    s.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_increasing() {
        let g = IdGen::new(1);
        let mut prev = 0;
        for _ in 0..10_000 {
            let id = g.next();
            assert!(id > prev);
            prev = id;
        }
    }
}
