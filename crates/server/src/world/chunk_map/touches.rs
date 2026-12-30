use std::collections::VecDeque;

use super::ChunkPos;
use crate::world::pos_hash::PosMap;

pub struct Touches {
    purges: u64,
    held: PosMap<ChunkPos, u64>,
    rounds: VecDeque<Vec<ChunkPos>>,
}

impl Touches {
    pub fn new(timeout: i64) -> Touches {
        let rounds = usize::try_from(timeout).expect("a read's ticket times out") + 1;
        Touches { purges: 0, held: PosMap::default(), rounds: (0..rounds).map(|_| Vec::new()).collect() }
    }

    pub fn holds(&self, pos: ChunkPos) -> bool {
        self.held.contains_key(&pos)
    }

    pub fn touch(&mut self, pos: ChunkPos) -> bool {
        let last = self.held.insert(pos, self.purges);
        if last != Some(self.purges) {
            self.rounds.back_mut().expect("a ticket lasts at least one round").push(pos);
        }
        last.is_none()
    }

    pub fn purge(&mut self) -> Vec<ChunkPos> {
        self.purges += 1;
        let mut ended = self.rounds.pop_front().unwrap_or_default();
        let oldest = (self.purges + 1).checked_sub(self.rounds.len() as u64 + 1);
        ended.retain(|pos| {
            let ends = self.held.get(pos).zip(oldest).is_some_and(|(&touched, oldest)| touched < oldest);
            if ends {
                self.held.remove(pos);
            }
            ends
        });
        self.rounds.push_back(Vec::new());
        ended
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use calcite_random::{LegacyRandom, RandomSource};

    use super::Touches;

    #[test]
    fn a_touch_outlives_as_many_purges_as_its_timeout() {
        for timeout in [1, 3] {
            let mut touches = Touches::new(timeout);
            let mut left: BTreeMap<(i32, i32), i64> = BTreeMap::new();
            let mut random = LegacyRandom::new(timeout);
            for _ in 0..4000 {
                if random.next_int_bounded(4) > 0 {
                    let pos = (random.next_int_bounded(5), 0);
                    assert_eq!(touches.touch(pos), left.insert(pos, timeout).is_none());
                    continue;
                }
                let mut ended = touches.purge();
                ended.sort_unstable();
                left.values_mut().for_each(|left| *left -= 1);
                let expected: Vec<(i32, i32)> = left.iter().filter(|(_, left)| **left < 0).map(|(&pos, _)| pos).collect();
                left.retain(|_, left| *left >= 0);
                assert_eq!(ended, expected);
                assert!((0..5).all(|x| touches.holds((x, 0)) == left.contains_key(&(x, 0))));
            }
        }
    }
}
