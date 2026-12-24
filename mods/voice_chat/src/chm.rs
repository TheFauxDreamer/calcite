//! A map keyed by UUID that iterates as Java's `ConcurrentHashMap` does: by bucket of the spread hash, each bucket in
//! the order its entries came, the table doubling once it is three quarters full. The mod sends states and groups in
//! that order.

/// `ConcurrentHashMap.DEFAULT_CAPACITY`, the table a map made with `new ConcurrentHashMap<>()` starts with.
const DEFAULT_CAPACITY: usize = 16;

#[derive(Debug, Clone)]
pub struct ChmMap<V> {
    buckets: Vec<Vec<(u128, V)>>,
    size: usize,
}

impl<V> Default for ChmMap<V> {
    fn default() -> ChmMap<V> {
        ChmMap { buckets: Vec::new(), size: 0 }
    }
}

/// `ConcurrentHashMap.spread` of `UUID.hashCode`.
fn spread(key: u128) -> u32 {
    let hash = calcite_java::uuid_hash(key) as u32;
    (hash ^ (hash >> 16)) & 0x7fff_ffff
}

impl<V> ChmMap<V> {
    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    fn bucket(&self, key: u128) -> usize {
        spread(key) as usize & (self.buckets.len() - 1)
    }

    pub fn get(&self, key: u128) -> Option<&V> {
        if self.buckets.is_empty() {
            return None;
        }
        self.buckets[self.bucket(key)].iter().find(|(known, _)| *known == key).map(|(_, value)| value)
    }

    pub fn get_mut(&mut self, key: u128) -> Option<&mut V> {
        if self.buckets.is_empty() {
            return None;
        }
        let bucket = self.bucket(key);
        self.buckets[bucket].iter_mut().find(|(known, _)| *known == key).map(|(_, value)| value)
    }

    pub fn contains(&self, key: u128) -> bool {
        self.get(key).is_some()
    }

    /// `put`: a known key keeps its place.
    pub fn insert(&mut self, key: u128, value: V) {
        if self.buckets.is_empty() {
            self.buckets = (0..DEFAULT_CAPACITY).map(|_| Vec::new()).collect();
        }
        let bucket = self.bucket(key);
        if let Some((_, known)) = self.buckets[bucket].iter_mut().find(|(known, _)| *known == key) {
            *known = value;
            return;
        }
        self.buckets[bucket].push((key, value));
        self.size += 1;
        let capacity = self.buckets.len();
        if self.size >= capacity - (capacity >> 2) {
            self.grow();
        }
    }

    /// `transfer`: each bucket splits in two; the run at its end that goes the same way stays in order, and the entries
    /// before it are put in front, one by one, which reverses them.
    fn grow(&mut self) {
        let old = self.buckets.len();
        let mut grown: Vec<Vec<(u128, V)>> = (0..old * 2).map(|_| Vec::new()).collect();
        for (index, bucket) in std::mem::take(&mut self.buckets).into_iter().enumerate() {
            if bucket.is_empty() {
                continue;
            }
            let high = |key: u128| spread(key) as usize & old != 0;
            let mut last_run = 0;
            for position in 1..bucket.len() {
                if high(bucket[position].0) != high(bucket[position - 1].0) {
                    last_run = position;
                }
            }
            let mut low_list: Vec<(u128, V)> = Vec::new();
            let mut high_list: Vec<(u128, V)> = Vec::new();
            let mut entries = bucket.into_iter();
            let before: Vec<(u128, V)> = entries.by_ref().take(last_run).collect();
            let run: Vec<(u128, V)> = entries.collect();
            if high(run[0].0) {
                high_list = run;
            } else {
                low_list = run;
            }
            for entry in before {
                if high(entry.0) {
                    high_list.insert(0, entry);
                } else {
                    low_list.insert(0, entry);
                }
            }
            grown[index] = low_list;
            grown[index + old] = high_list;
        }
        self.buckets = grown;
    }

    pub fn remove(&mut self, key: u128) -> Option<V> {
        if self.buckets.is_empty() {
            return None;
        }
        let bucket = self.bucket(key);
        let position = self.buckets[bucket].iter().position(|(known, _)| *known == key)?;
        self.size -= 1;
        Some(self.buckets[bucket].remove(position).1)
    }

    pub fn iter(&self) -> impl Iterator<Item = (u128, &V)> {
        self.buckets.iter().flatten().map(|(key, value)| (*key, value))
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.buckets.iter().flatten().map(|(_, value)| value)
    }

    #[cfg(test)]
    pub fn keys(&self) -> Vec<u128> {
        self.iter().map(|(key, _)| key).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iterates_by_bucket() {
        let mut map = ChmMap::default();
        for key in [1u128, 17, 2, 33] {
            map.insert(key, ());
        }
        // UUID 1, 17 and 33 hash to 1, 17 and 33: buckets 1, 1 and 1; UUID 2 to bucket 2.
        assert_eq!(map.keys(), vec![1, 17, 33, 2]);
        map.remove(17);
        assert_eq!(map.keys(), vec![1, 33, 2]);
    }

    #[test]
    fn grows_at_three_quarters() {
        let mut map = ChmMap::default();
        for key in 0..12u128 {
            map.insert(key * 16, ());
        }
        assert_eq!(map.buckets.len(), 32);
        // In a table of 16 these all shared bucket 0; at 32, those with 16 set move up, in reverse before the last run.
        let keys = map.keys();
        assert_eq!(keys.len(), 12);
        assert_eq!(&keys[..6], &[160, 128, 96, 64, 32, 0][..]);
    }
}
