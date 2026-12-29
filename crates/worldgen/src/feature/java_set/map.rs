use super::PosSet;

/// A `HashMap<BlockPos, T>` that nothing is removed from, whose values come in Java's order.
pub struct PosMap<T> {
    keys: PosSet,
    values: Vec<T>,
}

impl<T> Default for PosMap<T> {
    fn default() -> PosMap<T> {
        PosMap { keys: PosSet::default(), values: Vec::new() }
    }
}

impl<T: Copy> PosMap<T> {
    pub fn put(&mut self, position: [i32; 3], value: T) {
        match self.keys.index(position) {
            Some(index) => self.values[index] = value,
            None => {
                self.keys.insert(position);
                self.values.push(value);
            }
        }
    }

    pub fn get(&self, position: [i32; 3]) -> Option<T> {
        self.keys.index(position).map(|index| self.values[index])
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = ([i32; 3], T)> + '_ {
        self.keys.iter().zip(self.values())
    }

    pub fn values(&self) -> impl Iterator<Item = T> + '_ {
        self.keys.order().map(|index| self.values[index])
    }
}
