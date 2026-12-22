use calcite_java::OpenHashMap;
use calcite_world::pos_hash::PosSet;

use super::{Owner, Sight, Tracked};
use crate::game::entities::{Entities, NO_SLOT};

pub struct Row {
    pub id: i32,
    pub slot: u32,
    pub owner: Owner,
    pub section: [i32; 3],
}

const ANYWHERE: [f64; 2] = [f64::NAN; 2];
const NOWHERE: [f64; 2] = [f64::INFINITY; 2];

impl Row {
    fn place(&self, entities: &Entities) -> [f64; 2] {
        if self.slot == NO_SLOT {
            return ANYWHERE;
        }
        match entities.spot_in_slot(self.id, self.slot) {
            Some(spot) if spot.carrying => ANYWHERE,
            Some(spot) => [spot.position[0], spot.position[2]],
            None => NOWHERE,
        }
    }
}

#[derive(Default)]
pub struct Roster {
    rows: Vec<Row>,
    places: Vec<[f64; 2]>,
    placed: Option<u64>,
    current: bool,
    concerned: Vec<i32>,
}

impl Roster {
    pub fn outdate(&mut self) {
        self.current = false;
    }

    fn refresh(&mut self, tracked: &OpenHashMap<i32, Tracked>) {
        if self.current {
            return;
        }
        self.rows.clear();
        self.rows.extend(tracked.iter().map(|(&id, tracked)| Row { id, slot: if tracked.owner == Owner::Entity { tracked.slot } else { NO_SLOT }, owner: tracked.owner, section: tracked.last_section }));
        self.current = true;
        self.placed = None;
    }

    pub fn lend(&mut self, tracked: &OpenHashMap<i32, Tracked>) -> Vec<Row> {
        self.refresh(tracked);
        std::mem::take(&mut self.rows)
    }

    pub fn give_back(&mut self, rows: Vec<Row>) {
        self.rows = rows;
    }

    pub fn concerned(&mut self, tracked: &OpenHashMap<i32, Tracked>, sight: &Sight, entities: &Entities, seen: &PosSet<i32>) -> &[i32] {
        self.refresh(tracked);
        let Roster { rows, places, placed, concerned, .. } = self;
        if *placed != Some(entities.stirs()) {
            places.clear();
            places.extend(rows.iter().map(|row| row.place(entities)));
            *placed = Some(entities.stirs());
        }
        let near = |place: &[f64; 2]| !sight.is_beyond_view(*place);
        concerned.clear();
        concerned.extend(rows.iter().zip(&*places).filter(|(_, place)| near(place)).map(|(row, _)| row.id));
        if concerned.iter().filter(|id| seen.contains(id)).count() < seen.len() {
            concerned.clear();
            concerned.extend(rows.iter().zip(&*places).filter(|(row, place)| near(place) || seen.contains(&row.id)).map(|(row, _)| row.id));
        }
        concerned
    }
}
