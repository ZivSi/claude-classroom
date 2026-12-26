//! Keeps what was used lately.

use std::collections::HashMap;
use std::hash::Hash;

/// When the new half is full, it becomes the old one, and what is still only in the old one then goes.
pub struct Cache<K, V> {
    new: HashMap<K, V>,
    old: HashMap<K, V>,
    size: usize,
    limit: usize,
}

impl<K: Hash + Eq, V: Clone> Cache<K, V> {
    /// The sizes of one half may add up to `limit`.
    pub fn new(limit: usize) -> Self {
        Cache { new: HashMap::new(), old: HashMap::new(), size: 0, limit }
    }
    pub fn get(&mut self, key: &K, size: impl Fn(&V) -> usize) -> Option<V> {
        if let Some(v) = self.new.get(key) {
            return Some(v.clone());
        }
        let (key, v) = self.old.remove_entry(key)?;
        self.add(key, v.clone(), size(&v));
        Some(v)
    }
    pub fn add(&mut self, key: K, value: V, size: usize) {
        if self.size + size > self.limit {
            self.old = std::mem::take(&mut self.new);
            self.size = 0;
        }
        self.size += size;
        self.new.insert(key, value);
    }
    pub fn clear(&mut self) {
        *self = Cache::new(self.limit);
    }
}
