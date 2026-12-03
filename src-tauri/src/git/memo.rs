//! Process-wide memos for results that depend only on commit ids.
//!
//! A commit id names fixed content, so "is A merged into B", "how far apart
//! are A and B" or "what's this commit's patch id" never change: the Branches
//! view can reuse them across refreshes instead of recomputing per branch
//! every time. Bounded: a memo is cleared when it grows past its cap.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{LazyLock, Mutex};

pub struct Memo<K, V> {
    map: LazyLock<Mutex<HashMap<K, V>>>,
    cap: usize,
}

impl<K: Eq + Hash, V: Clone> Memo<K, V> {
    pub const fn new(cap: usize) -> Self {
        Self {
            map: LazyLock::new(|| Mutex::new(HashMap::new())),
            cap,
        }
    }

    /// The memoised value for `key`, if it has been worked out.
    pub fn get(&self, key: &K) -> Option<V> {
        self.map.lock().ok().and_then(|m| m.get(key).cloned())
    }

    /// The memoised value for `key`, computing it with `f` the first time.
    /// (`f` runs without the lock held, so memos can nest.)
    pub fn get_or(&self, key: K, f: impl FnOnce() -> V) -> V {
        if let Some(v) = self.map.lock().ok().and_then(|m| m.get(&key).cloned()) {
            return v;
        }
        let v = f();
        if let Ok(mut m) = self.map.lock() {
            if m.len() >= self.cap {
                m.clear();
            }
            m.insert(key, v.clone());
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_once_per_key_and_stays_bounded() {
        static M: Memo<u32, u32> = Memo::new(2);
        let mut calls = 0;
        assert_eq!(
            M.get_or(1, || {
                calls += 1;
                10
            }),
            10
        );
        assert_eq!(
            M.get_or(1, || {
                calls += 1;
                99
            }),
            10
        );
        assert_eq!(calls, 1);
        M.get_or(2, || 20);
        M.get_or(3, || 30); // over the cap: cleared, then 3 stored
        assert_eq!(M.get_or(1, || 11), 11);
    }
}
