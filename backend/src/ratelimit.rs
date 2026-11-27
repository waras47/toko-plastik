//! Login attempt limiter.
//!
//! A cashier PIN is only 4 digits, so without a limiter all 10,000
//! possibilities could be tried in minutes. Only **failed attempts** are
//! counted here, so normal logins — including `smoke.sh`, which logs in many
//! times — are never affected.
//!
//! ponytail: fixed window held in process memory. Enough for one API instance.
//! Switch to a Redis counter when the API scales past a single replica,
//! because each replica would otherwise keep its own budget.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct RateLimiter {
    fails: Mutex<HashMap<String, (Instant, u32)>>,
    window: Duration,
}

impl RateLimiter {
    pub fn new(window: Duration) -> Self {
        Self { fails: Mutex::new(HashMap::new()), window }
    }

    /// Seconds left in the block, or `None` while attempts are still allowed.
    /// `max` is a parameter because the per-username budget is tighter than the
    /// per-address one, while the window is the same.
    pub fn blocked_for(&self, key: &str, max: u32) -> Option<u64> {
        let fails = self.fails.lock().expect("mutex rate limiter keracunan");
        match fails.get(key) {
            Some((start, n)) if *n >= max => {
                let left = self.window.checked_sub(start.elapsed())?;
                Some(left.as_secs() + 1)
            }
            _ => None,
        }
    }

    pub fn record_failure(&self, key: &str) {
        let mut fails = self.fails.lock().expect("mutex rate limiter keracunan");
        let now = Instant::now();
        // Cleaned as the map grows; without this dead entries pile up forever.
        if fails.len() > 10_000 {
            fails.retain(|_, (start, _)| now.duration_since(*start) < self.window);
        }
        let entry = fails.entry(key.to_string()).or_insert((now, 0));
        if now.duration_since(entry.0) >= self.window {
            *entry = (now, 0);
        }
        entry.1 += 1;
    }

    /// A successful login clears the failure record, so a cashier who mistypes
    /// a few times and then gets it right carries no leftover count.
    pub fn reset(&self, key: &str) {
        self.fails.lock().expect("mutex rate limiter keracunan").remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memblokir_setelah_batas_gagal() {
        let rl = RateLimiter::new(Duration::from_secs(60));
        assert!(rl.blocked_for("user:kasir", 3).is_none());

        rl.record_failure("user:kasir");
        rl.record_failure("user:kasir");
        assert!(rl.blocked_for("user:kasir", 3).is_none(), "belum mencapai batas");

        rl.record_failure("user:kasir");
        assert!(rl.blocked_for("user:kasir", 3).is_some(), "percobaan ke-3 memblokir");

        // Other keys get their own budget.
        assert!(rl.blocked_for("user:owner", 3).is_none());
        // The looser budget is untouched by 3 failures.
        assert!(rl.blocked_for("user:kasir", 10).is_none());
    }

    #[test]
    fn login_berhasil_menghapus_hitungan() {
        let rl = RateLimiter::new(Duration::from_secs(60));
        rl.record_failure("user:kasir");
        rl.record_failure("user:kasir");
        assert!(rl.blocked_for("user:kasir", 2).is_some());

        rl.reset("user:kasir");
        assert!(rl.blocked_for("user:kasir", 2).is_none());
    }

    #[test]
    fn jendela_habis_memulai_hitungan_baru() {
        let rl = RateLimiter::new(Duration::from_millis(50));
        rl.record_failure("ip:10.0.0.1");
        rl.record_failure("ip:10.0.0.1");
        assert!(rl.blocked_for("ip:10.0.0.1", 2).is_some());

        std::thread::sleep(Duration::from_millis(60));
        // Window passed: the block ends, and the next failure starts from zero.
        assert!(rl.blocked_for("ip:10.0.0.1", 2).is_none());
        rl.record_failure("ip:10.0.0.1");
        assert!(rl.blocked_for("ip:10.0.0.1", 2).is_none());
    }
}
