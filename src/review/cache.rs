//! Per-worker, process-local content cache. No repository data is persisted.
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
#[derive(PartialEq, Eq, Clone)]
pub(super) struct Key([u8; 32], String, usize, u64, u64, bool, usize, bool);
impl Key {
    pub fn new(data: &[u8], name: &str, variant: usize) -> Self {
        Self(
            Sha256::digest(data).into(),
            name.rsplit('/').next().unwrap_or("").to_owned(),
            variant,
            super::settings::current().input_limit(),
            super::settings::current().raster_limit(),
            super::settings::current().pointer_only,
            super::settings::current().frame_limit(),
            super::settings::current().skip_analysis,
        )
    }
    pub fn digest(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
}
// All preview workers compete for the same pool. Refuse cache insertion
// under pressure, without failing the underlying preview.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
struct Budget(AtomicUsize);
static AVAILABLE: Budget = Budget(AtomicUsize::new(64 * 1024 * 1024));
pub(super) struct Reservation<'a> {
    pool: &'a Budget,
    bytes: usize,
}
static SOURCES: Budget = Budget(AtomicUsize::new(128 * 1024 * 1024));
pub(super) fn source(bytes: usize) -> Option<std::sync::Arc<Reservation<'static>>> {
    SOURCES.reserve(bytes).map(std::sync::Arc::new)
}
impl Budget {
    fn reserve(&self, bytes: usize) -> Option<Reservation<'_>> {
        self.0
            .fetch_update(Relaxed, Relaxed, |left| left.checked_sub(bytes))
            .ok()?;
        Some(Reservation { pool: self, bytes })
    }
}
impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.pool.0.fetch_add(self.bytes, Relaxed);
    }
}
pub(super) struct Cache<T> {
    entries: VecDeque<(Key, T, Reservation<'static>)>,
    used: usize,
    limit: usize,
}
impl<T: Clone> Cache<T> {
    pub fn new(limit: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            used: 0,
            limit,
        }
    }
    fn trim(&mut self) -> usize {
        let target =
            self.limit * usize::from(super::settings::current().cache_percent.min(100)) / 100;
        while self.used > target {
            let Some((_, _, n)) = self.entries.pop_front() else {
                break;
            };
            self.used -= n.bytes;
        }
        target
    }
    pub fn get(&mut self, key: &Key) -> Option<T> {
        self.trim();
        let i = self.entries.iter().position(|entry| entry.0 == *key)?;
        let item = self.entries.remove(i)?;
        let result = item.1.clone();
        self.entries.push_back(item);
        Some(result)
    }
    pub fn put(&mut self, key: Key, item: &T, size: usize) {
        let size = size.saturating_add(key.1.len()).saturating_add(256);
        let limit = self.trim();
        if size > limit / 2 {
            return;
        }
        if let Some(i) = self.entries.iter().position(|e| e.0 == key) {
            self.used -= self.entries.remove(i).unwrap().2.bytes;
        }
        while self.entries.len() >= 128 || self.used + size > limit {
            if let Some((_, _, n)) = self.entries.pop_front() {
                self.used -= n.bytes
            } else {
                break;
            }
        }
        let Some(reservation) = AVAILABLE.reserve(size) else {
            return;
        };
        self.entries.push_back((key, item.clone(), reservation));
        self.used += size;
    }
}
#[test]
fn lru_and_identity() {
    let mut entries = Cache::new(1000);
    let key = |i| Key::new(&[i], "a.png", 1);
    entries.put(key(0), &1, 200);
    entries.put(key(1), &2, 200);
    assert_eq!(entries.get(&key(0)), Some(1));
    entries.put(key(2), &3, 200);
    assert_eq!(entries.get(&key(1)), None);
    assert_eq!(entries.get(&key(0)), Some(1));
    assert!(entries.get(&Key::new(&[0], "a.png", 2)).is_none());
    assert!(entries.get(&Key::new(&[0], "a.tga", 1)).is_none());
    entries.put(key(3), &4, 1000);
    assert!(entries.get(&key(3)).is_none());
}

#[test]
fn budget_and_settings_identity() {
    let saved = super::settings::current();
    let mut cache = Cache::new(4096);
    let key = || Key::new(b"abc", "a.png", 1);
    cache.put(key(), &1, 10);
    let mut limited = saved;
    limited.raster_mib = 8;
    limited.activate();
    assert!(cache.get(&key()).is_none());
    limited.cache_percent = 0;
    limited.activate();
    cache.put(key(), &2, 1);
    assert_eq!(cache.used, 0);
    saved.activate();
    assert!(cache.get(&key()).is_none());
}

#[test]
fn concurrent_reservations_return_capacity() {
    let pool = Budget(AtomicUsize::new(100));
    let held = pool.reserve(60).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            assert!(pool.reserve(41).is_none());
            assert!(pool.reserve(usize::MAX).is_none());
            let _rest = pool.reserve(40).unwrap();
            assert!(pool.reserve(1).is_none());
        });
    });
    assert_eq!(pool.0.load(Relaxed), 40);
    drop(held);
    assert!(pool.reserve(100).is_some());
}
