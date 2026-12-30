use std::sync::OnceLock;

use calcite_java::{JavaHash, JavaHashSet, OpenHashMap, copied_capacity, hash_map_order, hash_map_order_in};
use calcite_protocol::play::StatValue;
use calcite_world::{StatKey, stat_types, stat_values};

const LOAD_FACTOR: f32 = 0.75;
const DEFAULT_TABLE: usize = 16;
const SMALL_TABLE: usize = 16;
const COPY_MIN_SIZE: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq)]
struct StatId {
    key: StatKey,
    hash: i32,
}

impl StatId {
    fn new(key: StatKey) -> StatId {
        StatId { key, hash: stat_hash(key) }
    }
}

fn stat_hash(key: StatKey) -> i32 {
    static KINDS: OnceLock<Vec<OnceLock<Vec<i32>>>> = OnceLock::new();
    let kinds = KINDS.get_or_init(|| (0..stat_types().entries.len()).map(|_| OnceLock::new()).collect());
    let values = || (0..stat_values(key.kind).entries.len()).map(|value| name_hash(StatKey { value, ..key })).collect();
    kinds.get(key.kind).and_then(|kind| kind.get_or_init(values).get(key.value).copied()).unwrap_or_else(|| name_hash(key))
}

fn name_hash(key: StatKey) -> i32 {
    let kind = stat_types().name_of(key.kind).unwrap_or_default();
    let value = stat_values(key.kind).name_of(key.value).unwrap_or_default();
    let dotted = |name: &'static str| name.encode_utf16().map(|unit| if unit == u16::from(b':') { u16::from(b'.') } else { unit });
    dotted(kind)
        .chain([u16::from(b':')])
        .chain(dotted(value))
        .fold(0i32, |hash, unit| hash.wrapping_mul(31).wrapping_add(i32::from(unit)))
}

impl JavaHash for StatId {
    fn java_hash(&self) -> i32 {
        self.hash
    }
}

struct Counted {
    count: i32,
    dirty: bool,
}

#[derive(Default)]
pub struct StatCounter {
    values: OpenHashMap<StatId, Counted>,
    dirty: JavaHashSet<StatId>,
}

impl StatCounter {
    pub fn load(&mut self, stats: &[(StatKey, i32)]) {
        let ids: Vec<(StatId, i32)> = stats.iter().map(|&(key, count)| (StatId::new(key), count)).collect();
        let hashes: Vec<i32> = ids.iter().map(|(id, _)| id.hash).collect();
        let table = grouped_map_table(&group_sizes(stats));
        self.values.try_capacity(self.values.len() + ids.len());
        for index in hash_map_order_in(&hashes, table.max(1)) {
            let (id, count) = ids[index];
            let dirty = self.values.get(&id).is_some_and(|counted| counted.dirty);
            self.values.insert(id, Counted { count, dirty });
        }
    }

    pub fn get(&self, key: StatKey) -> i32 {
        self.count(&StatId::new(key))
    }

    fn count(&self, id: &StatId) -> i32 {
        self.values.get(id).map_or(0, |counted| counted.count)
    }

    pub fn set(&mut self, key: StatKey, count: i32) {
        self.change(key, |_| count);
    }

    pub fn change(&mut self, key: StatKey, change: impl FnOnce(i32) -> i32) {
        let id = StatId::new(key);
        match self.values.get_mut(&id) {
            Some(counted) => {
                counted.count = change(counted.count);
                if std::mem::replace(&mut counted.dirty, true) {
                    return;
                }
            }
            None => {
                self.values.insert(id, Counted { count: change(0), dirty: true });
            }
        }
        self.dirty.insert(id);
    }

    pub fn entries(&self) -> Vec<(StatKey, i32)> {
        let all: Vec<(StatId, i32)> = self.values.iter().map(|(id, counted)| (*id, counted.count)).collect();
        let mut kinds: Vec<usize> = Vec::new();
        for (id, _) in &all {
            if !kinds.contains(&id.key.kind) {
                kinds.push(id.key.kind);
            }
        }
        let mut entries = Vec::with_capacity(all.len());
        for kind in kinds {
            let group: Vec<(StatId, i32)> = all.iter().filter(|(id, _)| id.key.kind == kind).copied().collect();
            let hashes: Vec<i32> = group.iter().map(|(id, _)| id.hash).collect();
            entries.extend(hash_map_order(&hashes).into_iter().map(|index| (group[index].0.key, group[index].1)));
        }
        entries
    }

    pub fn mark_all_dirty(&mut self) {
        let ids: Vec<StatId> = self.values.keys().copied().collect();
        for id in ids {
            if let Some(counted) = self.values.get_mut(&id) {
                counted.dirty = true;
            }
            self.dirty.insert(id);
        }
    }

    pub fn take_dirty(&mut self) -> Vec<StatValue> {
        let mut copy = JavaHashSet::with_table(copied_capacity(self.dirty.len().max(COPY_MIN_SIZE)));
        for id in self.dirty.iter() {
            copy.insert(*id);
        }
        for id in copy.iter() {
            if let Some(counted) = self.values.get_mut(id) {
                counted.dirty = false;
            }
        }
        self.dirty.clear();
        let mut sent: OpenHashMap<StatId, i32> = OpenHashMap::default();
        for id in copy.iter() {
            sent.insert(*id, self.count(id));
        }
        sent.iter()
            .map(|(id, count)| StatValue { kind: id.key.kind as i32, value: id.key.value as i32, count: *count })
            .collect()
    }
}

fn group_sizes(stats: &[(StatKey, i32)]) -> Vec<usize> {
    let mut sizes: Vec<(usize, usize)> = Vec::new();
    for (key, _) in stats {
        match sizes.last_mut() {
            Some((kind, size)) if *kind == key.kind => *size += 1,
            _ => sizes.push((key.kind, 1)),
        }
    }
    sizes.into_iter().map(|(_, size)| size).collect()
}

fn grouped_map_table(groups: &[usize]) -> usize {
    let (mut table, mut threshold, mut size) = (0, 0, 0);
    for &group in groups {
        if table == 0 {
            let wanted = (group as f64 / f64::from(LOAD_FACTOR)).ceil() as usize;
            if wanted > threshold {
                threshold = wanted.next_power_of_two();
            }
        } else {
            while group > threshold {
                (table, threshold) = resized(table, threshold);
            }
        }
        for _ in 0..group {
            if table == 0 {
                (table, threshold) = resized(table, threshold);
            }
            size += 1;
            if size > threshold {
                (table, threshold) = resized(table, threshold);
            }
        }
    }
    table
}

fn resized(table: usize, threshold: usize) -> (usize, usize) {
    if table > 0 {
        let grown = table * 2;
        let limit = if table >= SMALL_TABLE { threshold * 2 } else { (grown as f32 * LOAD_FACTOR) as usize };
        return (grown, limit);
    }
    if threshold > 0 {
        return (threshold, (threshold as f32 * LOAD_FACTOR) as usize);
    }
    (DEFAULT_TABLE, (DEFAULT_TABLE as f32 * LOAD_FACTOR) as usize)
}
