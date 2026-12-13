// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Bellek içi token-bucket rate limit (tek sunucu varsayımı; ADR-0008).
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

pub struct RateLimiter {
    buckets: Mutex<HashMap<String, (f64, Instant)>>,
}

impl Default for RateLimiter {
    fn default() -> Self {
        RateLimiter {
            buckets: Mutex::new(HashMap::new()),
        }
    }
}

impl RateLimiter {
    /// `capacity` token, dakikada `per_minute` dolum. `true`: izinli.
    pub fn check(&self, key: &str, capacity: f64, per_minute: f64) -> bool {
        let mut m = self.buckets.lock().unwrap();
        let now = Instant::now();
        let e = m.entry(key.to_string()).or_insert((capacity, now));
        let elapsed = now.duration_since(e.1).as_secs_f64();
        e.0 = (e.0 + elapsed * per_minute / 60.0).min(capacity);
        e.1 = now;
        if e.0 >= 1.0 {
            e.0 -= 1.0;
            if m.len() > 10_000 {
                m.retain(|_, (t, at)| *t < capacity || now.duration_since(*at).as_secs() < 600);
            }
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bucket_exhausts_then_blocks_per_key() {
        let r = RateLimiter::default();
        assert!((0..3).all(|_| r.check("a", 3.0, 0.0)));
        assert!(!r.check("a", 3.0, 0.0));
        assert!(r.check("b", 3.0, 0.0), "anahtarlar bağımsız");
    }
}
