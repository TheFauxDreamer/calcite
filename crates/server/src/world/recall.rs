use super::Level;
use super::chunk_reads::Read;
pub use super::chunk_reads::Trace;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    level: usize,
    writes: u64,
    revision: u64,
}

const NEVER: Stamp = Stamp { level: 0, writes: 0, revision: 0 };

#[derive(Clone)]
pub struct Recall<K, T> {
    stamp: Stamp,
    key: K,
    trace: Trace,
    value: T,
}

#[derive(Clone, Copy)]
pub struct Moment(Stamp);

impl Level {
    pub fn moment(&self) -> Moment {
        Moment(self.stamp())
    }

    pub fn undisturbed(&self, moment: &mut Moment, traces: &[Trace; 2]) -> bool {
        let now = self.stamp();
        let Moment(seen) = *moment;
        if seen.level != now.level || seen != now && !traces.iter().all(|trace| self.unchanged(&seen, &now, trace)) {
            return false;
        }
        *moment = Moment(now);
        true
    }

    pub fn recall<K: PartialEq, T: Clone>(&self, memo: &mut Option<Box<Recall<K, T>>>, key: K, read: impl FnOnce() -> T) -> T {
        let known = |seen: &K| *seen == key;
        if let Some(value) = self.recalled(memo, known) {
            return value;
        }
        self.learn(memo, key, read)
    }

    pub fn recall_if<K, T: Clone>(&self, memo: &mut Option<Box<Recall<K, T>>>, known: impl FnOnce(&K) -> bool, key: impl FnOnce() -> K, read: impl FnOnce() -> T) -> T {
        match self.recalled(memo, known) {
            Some(value) => value,
            None => self.learn(memo, key(), read),
        }
    }

    fn stamp(&self) -> Stamp {
        Stamp { level: std::ptr::from_ref(self) as usize, writes: self.chunk_writes(), revision: self.chunk_map.revision() }
    }

    pub fn recalled<K, T: Clone>(&self, memo: &mut Option<Box<Recall<K, T>>>, known: impl FnOnce(&K) -> bool) -> Option<T> {
        let seen = memo.as_deref_mut()?;
        let stamp = self.stamp();
        if seen.stamp.level != stamp.level || !known(&seen.key) || seen.stamp != stamp && !self.unchanged(&seen.stamp, &stamp, &seen.trace) {
            return None;
        }
        seen.stamp = stamp;
        self.replay(&seen.trace);
        Some(seen.value.clone())
    }

    pub fn learn<K, T: Clone>(&self, memo: &mut Option<Box<Recall<K, T>>>, key: K, read: impl FnOnce() -> T) -> T {
        let stamp = self.stamp();
        let (value, trace) = self.chunk_reads.traced(read);
        let fresh = Recall { stamp: if trace.exact() { stamp } else { NEVER }, key, trace, value: value.clone() };
        match memo {
            Some(seen) => **seen = fresh,
            None => *memo = Some(Box::new(fresh)),
        }
        value
    }

    fn unchanged(&self, seen: &Stamp, now: &Stamp, trace: &Trace) -> bool {
        let (written, levelled) = (seen.writes != now.writes, seen.revision != now.revision);
        trace.reads().all(|read| {
            let (Read::Touch(chunk) | Read::Peek(chunk, _) | Read::Miss(chunk)) = read;
            (!written || self.chunks.quiet_since(chunk, seen.writes)) && (!levelled || self.chunk_map.quiet_since(chunk, seen.revision))
        })
    }

    pub fn replay(&self, trace: &Trace) {
        for read in trace.reads() {
            match read {
                Read::Touch(chunk) => self.touch_chunk(chunk),
                Read::Peek(chunk, present) => self.chunk_reads.peek(chunk, present),
                Read::Miss(chunk) => self.chunk_reads.miss(chunk),
            }
        }
    }
}
