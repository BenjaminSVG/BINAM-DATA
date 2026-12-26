use super::{Language, ScriptPolicy};
use std::collections::{hash_map::RandomState, VecDeque};
use std::hash::{BuildHasher, Hash};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(super) const ENTRY_BYTES: usize = 4 << 20;
const CACHE_BYTES: usize = 16 << 20;
const MAX_ENTRIES: usize = 32;

#[derive(Default, Clone)]
pub struct ScriptCache(Arc<Mutex<Cache>>);

#[derive(Default)]
struct Cache {
    policy: ScriptPolicy,
    revision: u64,
    hash: RandomState,
    entries: VecDeque<Entry>,
    bytes: usize,
}

#[derive(PartialEq, Eq, Hash)]
pub(super) struct Key {
    pub language: Language,
    pub exe: PathBuf,
    pub script: String,
    pub inputs: Vec<u8>,
}

impl Key {
    pub fn bytes(&self) -> usize {
        self.exe.as_os_str().len() + self.script.len() + self.inputs.len()
    }
}

struct Entry {
    key: Key,
    hash: u64,
    output: Arc<[u8]>,
    expires: Instant,
}

impl Entry {
    fn bytes(&self) -> usize {
        self.key.bytes() + self.output.len()
    }
}

impl ScriptCache {
    pub(super) fn prepare(&self, policy: &ScriptPolicy, revision: u64, refresh: bool) {
        let mut cache = self.0.lock().unwrap();
        if cache.policy != *policy || cache.revision != revision || refresh {
            cache.entries.clear();
            cache.bytes = 0;
            cache.policy = policy.clone();
            cache.revision = revision;
        }
        cache.expire();
    }

    pub(super) fn get(&self, key: &Key) -> Option<Arc<[u8]>> {
        let mut cache = self.0.lock().unwrap();
        cache.expire();
        let hash = cache.hash.hash_one(key);
        cache
            .entries
            .iter()
            .find(|entry| entry.hash == hash && entry.key == *key)
            .map(|entry| entry.output.clone())
    }

    pub(super) fn insert(&self, key: Key, output: Vec<u8>, ttl: Duration) {
        let bytes = key.bytes() + output.len();
        if ttl.is_zero() || bytes > ENTRY_BYTES {
            return;
        }
        let mut cache = self.0.lock().unwrap();
        cache.expire();
        let hash = cache.hash.hash_one(&key);
        if let Some(index) = cache
            .entries
            .iter()
            .position(|entry| entry.hash == hash && entry.key == key)
        {
            cache.bytes -= cache.entries.remove(index).unwrap().bytes();
        }
        while cache.entries.len() >= MAX_ENTRIES || cache.bytes + bytes > CACHE_BYTES {
            cache.bytes -= cache.entries.pop_front().unwrap().bytes();
        }
        cache.entries.push_back(Entry {
            key,
            hash,
            output: output.into(),
            expires: Instant::now() + ttl,
        });
        cache.bytes += bytes;
    }
}

impl Cache {
    fn expire(&mut self) {
        let now = Instant::now();
        self.entries.retain(|entry| {
            if entry.expires > now {
                true
            } else {
                self.bytes -= entry.bytes();
                false
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(index: usize) -> Key {
        Key {
            language: Language::Python,
            exe: "python".into(),
            script: "out = dataset.copy()".into(),
            inputs: index.to_le_bytes().to_vec(),
        }
    }

    #[test]
    fn bounds_and_exact_identity() {
        let cache = ScriptCache::default();
        let ttl = Duration::from_secs(60);
        for index in 0..=MAX_ENTRIES {
            cache.insert(key(index), vec![1], ttl);
        }
        assert!(cache.get(&key(0)).is_none());
        assert_eq!(cache.get(&key(MAX_ENTRIES)).unwrap().as_ref(), &[1]);
        let mut other_language = key(MAX_ENTRIES);
        other_language.language = Language::R;
        assert!(cache.get(&other_language).is_none());
        let mut other_exe = key(MAX_ENTRIES);
        other_exe.exe = "other/python".into();
        assert!(cache.get(&other_exe).is_none());
        let mut other_script = key(MAX_ENTRIES);
        other_script.script.push('\n');
        assert!(cache.get(&other_script).is_none());

        cache.insert(key(100), vec![0; ENTRY_BYTES], ttl);
        assert!(cache.get(&key(100)).is_none());
        for index in 101..106 {
            cache.insert(key(index), vec![0; ENTRY_BYTES - key(index).bytes()], ttl);
        }
        assert!(cache.get(&key(101)).is_none());
        assert!(cache.get(&key(105)).is_some());
        assert_eq!(cache.0.lock().unwrap().bytes, CACHE_BYTES);
    }

    #[test]
    fn settings_revision_invalidates_even_if_policy_was_restored() {
        let cache = ScriptCache::default();
        let settings = ScriptPolicy::default();
        cache.prepare(&settings, 1, false);
        cache.insert(key(0), vec![1], Duration::from_secs(60));
        cache.prepare(&settings, 1, false);
        assert!(cache.get(&key(0)).is_some());
        cache.prepare(&settings, 3, false);
        assert!(cache.get(&key(0)).is_none());
    }
}
