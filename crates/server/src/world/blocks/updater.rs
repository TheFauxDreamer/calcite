use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction};

use super::super::redstone::{Orientation, with_front};
use super::{Level, Pos, UPDATE_SKIP_SHAPE_UPDATE_ON_WIRE, named};
use crate::log;

static REDSTONE_WIRE: LazyLock<Block> = LazyLock::new(|| named("minecraft:redstone_wire"));

const UPDATE_ORDER: [Direction; 6] = [
    Direction::West,
    Direction::East,
    Direction::Down,
    Direction::Up,
    Direction::North,
    Direction::South,
];
const DEFAULT_MAX_CHAINED: i32 = 1_000_000;

#[derive(Clone, Copy)]
enum Update {
    Shape {
        direction: Direction,
        neighbor_state: BlockState,
        pos: Pos,
        flags: u32,
        limit: i32,
    },
    Full {
        state: BlockState,
        pos: Pos,
        block: Block,
        orientation: Option<Orientation>,
        moved: bool,
    },
    Simple {
        pos: Pos,
        block: Block,
        orientation: Option<Orientation>,
    },
    Multi {
        source: Pos,
        block: Block,
        orientation: Option<Orientation>,
        skip: Option<Direction>,
        index: usize,
    },
}

pub struct Updater {
    pub(super) max: i32,
    stack: Vec<Update>,
    added: Vec<Update>,
    count: i32,
    watched: Option<Vec<Pos>>,
}

impl Update {
    fn updated_positions(self, into: &mut Vec<Pos>) {
        match self {
            Update::Shape { pos, .. } | Update::Full { pos, .. } | Update::Simple { pos, .. } => into.push(pos),
            Update::Multi { source, skip, .. } => {
                into.extend(UPDATE_ORDER.into_iter().filter(|&direction| Some(direction) != skip).map(|direction| direction.relative(source)));
            }
        }
    }
}

impl Default for Updater {
    fn default() -> Updater {
        Updater {
            max: DEFAULT_MAX_CHAINED,
            stack: Vec::new(),
            added: Vec::new(),
            count: 0,
            watched: None,
        }
    }
}

impl Level {
    pub fn watch_neighbor_updates(&mut self, watched: bool) {
        let updater = &mut self.blocks.updater;
        if watched != updater.watched.is_some() {
            updater.watched = watched.then(Vec::new);
        }
    }

    pub fn take_neighbor_updates(&mut self) -> Vec<Pos> {
        self.blocks.updater.watched.as_mut().map(std::mem::take).unwrap_or_default()
    }

    pub fn update_neighbors_at(&mut self, source: Pos, block: Block) {
        self.aether_neighbors_notified(source);
        let orientation = self.initial_orientation(None, None);
        self.update_neighbors_oriented(source, block, orientation);
    }

    pub(in crate::world) fn update_neighbors_oriented(&mut self, source: Pos, block: Block, orientation: Option<Orientation>) {
        self.update_neighbors_except(source, block, None, orientation);
    }

    pub(in crate::world) fn update_neighbors_except(&mut self, source: Pos, block: Block, skip: Option<Direction>, orientation: Option<Orientation>) {
        if skip.is_some() && self.aether_neighbors_notified(source) {
            return;
        }
        let index = usize::from(skip == Some(UPDATE_ORDER[0]));
        self.add_and_run(source, Update::Multi { source, block, orientation, skip, index });
    }

    pub fn neighbor_changed(&mut self, state: BlockState, pos: Pos, block: Block) {
        self.neighbor_changed_moved(state, pos, block, None, false);
    }

    pub(in crate::world) fn neighbor_changed_moved(&mut self, state: BlockState, pos: Pos, block: Block, orientation: Option<Orientation>, moved: bool) {
        self.add_and_run(pos, Update::Full { state, pos, block, orientation, moved });
    }

    pub(in crate::world) fn neighbor_changed_at(&mut self, pos: Pos, block: Block, orientation: Option<Orientation>) {
        self.add_and_run(pos, Update::Simple { pos, block, orientation });
    }

    pub(in crate::world) fn update_neighbour_shapes(&mut self, state: BlockState, pos: Pos, flags: u32, limit: i32) {
        for direction in calcite_worldgen::feature::shape::UPDATE_SHAPE_ORDER {
            let neighbor = direction.relative(pos);
            self.neighbor_shape_changed(direction.opposite(), neighbor, state, flags, limit);
        }
    }

    pub(in crate::world) fn neighbor_shape_changed(
        &mut self,
        direction: Direction,
        pos: Pos,
        neighbor_state: BlockState,
        flags: u32,
        limit: i32,
    ) {
        self.add_and_run(
            pos,
            Update::Shape {
                direction,
                neighbor_state,
                pos,
                flags,
                limit,
            },
        );
    }

    fn add_and_run(&mut self, [x, y, z]: Pos, update: Update) {
        let updater = &mut self.blocks.updater;
        let running = updater.count > 0;
        let too_many = updater.max >= 0 && updater.count >= updater.max;
        updater.count += 1;
        if !too_many {
            if running {
                updater.added.push(update);
            } else {
                updater.stack.push(update);
            }
        } else if updater.count - 1 == updater.max {
            log::error(&format!(
                "Too many chained neighbor updates. Skipping the rest. First skipped position: {x}, {y}, {z}"
            ));
        }
        if !running {
            self.run_updates();
        }
    }

    fn run_updates(&mut self) {
        loop {
            let updater = &mut self.blocks.updater;
            if updater.stack.is_empty() && updater.added.is_empty() {
                break;
            }
            while let Some(update) = updater.added.pop() {
                updater.stack.push(update);
            }
            let top = updater.stack.len() - 1;
            let next = updater.stack[top];
            if let Some(watched) = &mut updater.watched {
                next.updated_positions(watched);
            }
            loop {
                if !self.run_next(top) {
                    self.blocks.updater.stack.pop();
                    break;
                }
                if !self.blocks.updater.added.is_empty() {
                    break;
                }
            }
        }
        let updater = &mut self.blocks.updater;
        updater.stack.clear();
        updater.added.clear();
        updater.count = 0;
    }

    fn run_next(&mut self, top: usize) -> bool {
        match self.blocks.updater.stack[top] {
            Update::Shape {
                direction,
                neighbor_state,
                pos,
                flags,
                limit,
            } => {
                self.execute_shape_update(direction, pos, neighbor_state, flags, limit);
                false
            }
            Update::Full { state, pos, block, orientation, moved } => {
                self.handle_neighbor_changed(state, pos, block, orientation, moved);
                false
            }
            Update::Simple { pos, block, orientation } => {
                self.handle_neighbor_changed(self.block(pos), pos, block, orientation, false);
                false
            }
            Update::Multi { source, block, orientation, skip, index } => {
                let direction = UPDATE_ORDER[index];
                let pos = direction.relative(source);
                let state = self.block(pos);
                let started = if self.redstone_experiments() && orientation.is_none() {
                    self.initial_orientation(skip.map(Direction::opposite), None)
                } else {
                    orientation
                };
                self.handle_neighbor_changed(state, pos, block, with_front(started, direction), false);
                let mut next = index + 1;
                if next < UPDATE_ORDER.len() && Some(UPDATE_ORDER[next]) == skip {
                    next += 1;
                }
                if let Update::Multi { index, orientation, .. } = &mut self.blocks.updater.stack[top] {
                    *index = next;
                    *orientation = started;
                }
                next < UPDATE_ORDER.len()
            }
        }
    }

    fn execute_shape_update(
        &mut self,
        direction: Direction,
        pos: Pos,
        neighbor_state: BlockState,
        flags: u32,
        limit: i32,
    ) {
        let current = self.block(pos);
        if flags & UPDATE_SKIP_SHAPE_UPDATE_ON_WIRE != 0 && current.block() == *REDSTONE_WIRE {
            return;
        }
        let new = self.update_shape_ticking(current, pos, direction, neighbor_state);
        self.update_or_destroy(current, new, pos, flags, limit);
    }
}

