use crate::sampler::NodeId;

const PLACES: usize = 1 << 14;
const NO_NODE: NodeId = NodeId::MAX;
const MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;

#[derive(Clone, Copy)]
struct Held {
    column: i64,
    node: NodeId,
    level: i32,
}

#[derive(Default)]
pub(crate) struct ColumnLevels(Vec<Held>);

impl ColumnLevels {
    pub(crate) fn get(&self, node: NodeId, column: i64) -> Option<i32> {
        let held = self.0.get(place(node, column))?;
        (held.node == node && held.column == column).then_some(held.level)
    }

    pub(crate) fn keep(&mut self, node: NodeId, column: i64, level: i32) {
        if self.0.is_empty() {
            self.0 = vec![Held { column: 0, node: NO_NODE, level: 0 }; PLACES];
        }
        self.0[place(node, column)] = Held { column, node, level };
    }
}

fn place(node: NodeId, column: i64) -> usize {
    let mixed = (column as u64 ^ u64::from(node)).wrapping_mul(MULTIPLIER);
    ((mixed ^ mixed >> 32).wrapping_mul(MULTIPLIER) >> 40) as usize % PLACES
}
