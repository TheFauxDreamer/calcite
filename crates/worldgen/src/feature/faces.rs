use std::sync::LazyLock;

use calcite_data::{BlockState, Direction};

use crate::feature::blocks::flag;

static FACES: LazyLock<Box<[u8]>> = LazyLock::new(|| {
    (0..BlockState::count())
        .map(|id| {
            let state = BlockState::from_report_id(id as u16);
            Direction::ALL.into_iter().filter(|direction| flag(state, direction.name())).fold(0, |faces, direction| faces | bit(direction))
        })
        .collect()
});

pub fn bit(direction: Direction) -> u8 {
    1 << direction as u8
}

pub fn faces(state: BlockState) -> u8 {
    FACES[usize::from(state.id())]
}

pub fn has_face(state: BlockState, direction: Direction) -> bool {
    faces(state) & bit(direction) != 0
}
