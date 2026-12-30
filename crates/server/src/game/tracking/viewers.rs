use super::roster::BLOCK;
use crate::messages::ConnectionId;

#[derive(Default)]
pub struct Viewer {
    pub id: ConnectionId,
    pub card: usize,
    pub seen: Vec<u64>,
    pub unsure: Vec<u64>,
    pub view_changes: Option<u32>,
}

#[derive(Default)]
pub struct Viewers {
    list: Vec<Viewer>,
    blocks: usize,
}

fn spot(seat: u32) -> (usize, u64) {
    (seat as usize / BLOCK, 1 << (seat as usize % BLOCK))
}

impl Viewer {
    pub fn sees(&self, seat: u32) -> bool {
        let (block, bit) = spot(seat);
        self.seen[block] & bit != 0
    }

    pub fn note(&mut self, seat: u32, seen: bool, strayed: bool) {
        let (block, bit) = spot(seat);
        self.seen[block] = self.seen[block] & !bit | if seen { bit } else { 0 };
        self.unsure[block] = self.unsure[block] & !bit | if strayed { bit } else { 0 };
    }
}

impl Viewers {
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn ids(&self) -> impl Iterator<Item = ConnectionId> + '_ {
        self.list.iter().map(|viewer| viewer.id)
    }

    pub fn at(&self, at: usize) -> &Viewer {
        &self.list[at]
    }

    pub fn at_mut(&mut self, at: usize) -> &mut Viewer {
        &mut self.list[at]
    }

    pub fn find(&self, id: ConnectionId) -> Option<usize> {
        self.list.binary_search_by_key(&id, |viewer| viewer.id).ok()
    }

    pub fn find_or_add(&mut self, id: ConnectionId) -> usize {
        self.list.binary_search_by_key(&id, |viewer| viewer.id).unwrap_or_else(|at| {
            let viewer = Viewer { id, seen: vec![0; self.blocks], unsure: vec![0; self.blocks], ..Viewer::default() };
            self.list.insert(at, viewer);
            at
        })
    }

    pub fn remove(&mut self, id: ConnectionId) -> Option<Viewer> {
        self.find(id).map(|at| self.list.remove(at))
    }

    pub fn reach(&mut self, blocks: usize) {
        self.blocks = blocks;
        for viewer in &mut self.list {
            viewer.seen.resize(blocks, 0);
            viewer.unsure.resize(blocks, 0);
        }
    }

    pub fn see_alone(&mut self, seat: u32, seen_by: &[ConnectionId]) {
        for &id in seen_by {
            let at = self.find_or_add(id);
            self.list[at].note(seat, true, false);
        }
    }

    pub fn forget_seat(&mut self, seat: u32) {
        self.list.iter_mut().for_each(|viewer| viewer.note(seat, false, false));
    }

    pub fn trust(&mut self, seat: u32) {
        let (block, bit) = spot(seat);
        self.list.iter_mut().for_each(|viewer| viewer.unsure[block] &= !bit);
    }
}
